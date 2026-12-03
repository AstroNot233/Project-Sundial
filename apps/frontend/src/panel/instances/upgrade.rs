// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Version selection, preview, and progress for a whole-instance upgrade.

use std::{path::PathBuf, sync::Arc};

use axlauncher_core::{
    desktop::{
        content::{
            ContentInstance, InstanceUpgradeMod, InstanceUpgradeModAction, InstanceUpgradeModReason,
        },
        installation::{
            DesktopInstanceUpgrade, InstanceUpgradeMode, InstanceUpgradePlan,
            InstanceUpgradeProgress,
        },
        sources::DownloadOptions,
    },
    state::profile::{DiscoveredProfile, Game},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AsyncWindowContext, Button, ButtonVariants, Context, Disableable,
    Div, ElementId, Entity, IntoElement, Label, Render, Sizable, Task, WeakEntity, Window,
    WindowExt, h_flex, rems, v_flex,
};
use futures::{StreamExt, channel::mpsc};

use crate::i18n::{interpolate, tr};
use crate::panel::profile_creation::{ProfileCreation, ProfileRequested};

use super::RootView;

impl RootView {
    pub(super) fn instance_upgrade_button(
        &self,
        entry: &DiscoveredProfile,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let game = entry.profile.game()?.clone();
        if game.is_runtime_isolated() {
            return None;
        }
        let service = DesktopInstanceUpgrade::new(self.paths.clone()?, &self.events);
        let source = ContentInstance::new(entry);
        let name = entry.profile.instance.name.clone();
        Some(
            Button::new(ElementId::Name(
                format!("upgrade:{}", entry.directory.display()).into(),
            ))
            .label(tr(cx, "instances.upgrade.open"))
            .small()
            .ghost()
            .disabled(self.instance_files_busy(&entry.directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                let options = DownloadOptions::from_snapshot(view.settings.as_ref());
                open(
                    service.clone(),
                    source.clone(),
                    name.clone(),
                    &game,
                    options,
                    window,
                    cx,
                );
            })),
        )
    }
}

fn open(
    service: DesktopInstanceUpgrade,
    source: ContentInstance,
    name: String,
    game: &Game,
    options: DownloadOptions,
    window: &mut Window,
    cx: &mut App,
) {
    let title = interpolate(tr(cx, "instances.upgrade.title"), &[("name", &name)]);
    let copy_name = interpolate(tr(cx, "instances.upgrade.copy-name"), &[("name", &name)]);
    let backup_name = interpolate(tr(cx, "instances.upgrade.backup-name"), &[("name", &name)]);
    let width = rems(42.0).to_pixels(window.rem_size());
    let form = cx.new(|cx| {
        let mut form = ProfileCreation::new(true, options.clone(), window, cx);
        form.configure_upgrade(copy_name, game, window, cx);
        form
    });
    let editor = cx.new(|cx| {
        cx.subscribe_in(&form, window, UpgradeEditor::preview)
            .detach();
        UpgradeEditor {
            service,
            source,
            options,
            form,
            backup_name,
            phase: Phase::Choose(None),
        }
    });
    window.open_dialog(cx, move |dialog, _, _| {
        let cancel = editor.clone();
        dialog
            .title(title.clone())
            .width(width)
            .overlay_closable(false)
            .close_button(false)
            .on_cancel(move |_, _, cx| !cancel.read(cx).applying())
            .child(editor.clone())
    });
}

struct UpgradeEditor {
    service: DesktopInstanceUpgrade,
    source: ContentInstance,
    options: DownloadOptions,
    form: Entity<ProfileCreation>,
    backup_name: String,
    phase: Phase,
}

enum Phase {
    Choose(Option<String>),
    Planning,
    Review {
        plan: Arc<InstanceUpgradePlan>,
        name: String,
        target: Game,
    },
    Applying(InstanceUpgradeProgress),
}

impl UpgradeEditor {
    fn applying(&self) -> bool {
        matches!(self.phase, Phase::Applying(_))
    }

    fn preview(
        &mut self,
        _: &Entity<ProfileCreation>,
        ProfileRequested(name, target): &ProfileRequested,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(self.phase, Phase::Choose(_)) {
            return;
        }
        self.start_preview(name.clone(), target.clone(), window, cx);
    }

    fn retry_preview(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Phase::Review { name, target, .. } = &self.phase else {
            return;
        };
        self.start_preview(name.clone(), target.clone(), window, cx);
    }

    fn start_preview(
        &mut self,
        name: String,
        target: Game,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.phase = Phase::Planning;
        let game = target.clone();
        let service = self.service.clone();
        let source = self.source.clone();
        let task = cx.background_spawn(async move { service.preview_upgrade(source, game) });
        cx.spawn_in(window, async move |view, cx| {
            Self::finish_preview(view, cx, task.await, name, target);
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, in_place: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Phase::Review { plan, name, .. } = &self.phase else {
            return;
        };
        let (plan, name) = (Arc::clone(plan), name.clone());
        self.phase = Phase::Applying(InstanceUpgradeProgress::Copying);
        let (progress, updates) = mpsc::unbounded();
        let service = self.service.clone();
        let options = self.options.clone();
        let mode = if in_place {
            InstanceUpgradeMode::InPlace {
                backup_name: self.backup_name.clone(),
            }
        } else {
            InstanceUpgradeMode::Copy
        };
        let task = cx.background_spawn(async move {
            run_upgrade(service, &plan, name, mode, options, progress)
        });
        cx.spawn_in(window, async move |view, cx| {
            Self::watch_upgrade(view, cx, updates, task).await
        })
        .detach();
        cx.notify();
    }

    fn body(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        match &self.phase {
            Phase::Choose(error) => v_flex()
                .gap_3()
                .child(self.form.clone())
                .when_some(error.as_deref(), |body, error| {
                    body.child(Label::new(error.to_owned()).text_color(cx.theme().danger))
                })
                .into_any_element(),
            Phase::Planning => Label::new(tr(cx, "instances.upgrade.planning")).into_any_element(),
            Phase::Review { plan, name, target } => {
                Self::review(plan, name, &target_label(target), cx).into_any_element()
            }
            Phase::Applying(stage) => Label::new(tr(cx, progress_key(*stage))).into_any_element(),
        }
    }

    fn finish_preview(
        view: WeakEntity<UpgradeEditor>,
        cx: &mut AsyncWindowContext,
        result: Result<InstanceUpgradePlan, String>,
        name: String,
        target: Game,
    ) {
        let phase = match result {
            Ok(plan) => Phase::Review {
                plan: Arc::new(plan),
                name,
                target,
            },
            Err(error) => Phase::Choose(Some(error)),
        };
        if let Err(error) = view.update_in(cx, |view, _, cx| {
            view.phase = phase;
            cx.notify();
        }) {
            tracing::debug!(%error, "upgrade preview dialog closed");
        }
    }

    async fn watch_upgrade(
        view: WeakEntity<UpgradeEditor>,
        cx: &mut AsyncWindowContext,
        mut updates: mpsc::UnboundedReceiver<InstanceUpgradeProgress>,
        task: Task<Result<PathBuf, String>>,
    ) {
        while let Some(stage) = updates.next().await
            && Self::update_progress(&view, cx, stage)
        {}
        let result = task.await;
        if let Err(error) = view.update_in(cx, |view, window, cx| {
            match result {
                Ok(_) => window.close_dialog(cx),
                Err(error) => view.phase = Phase::Choose(Some(error)),
            }
            cx.notify();
        }) {
            tracing::debug!(%error, "instance upgrade dialog closed");
        }
    }

    fn update_progress(
        view: &WeakEntity<UpgradeEditor>,
        cx: &mut AsyncWindowContext,
        stage: InstanceUpgradeProgress,
    ) -> bool {
        view.update_in(cx, |view, _, cx| {
            view.phase = Phase::Applying(stage);
            cx.notify();
        })
        .is_ok()
    }

    fn upgrade_actions(review: bool, retry: bool, cx: &mut Context<'_, UpgradeEditor>) -> Div {
        h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("cancel-upgrade")
                    .label(tr(cx, "instances.upgrade.cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .children(retry.then(|| {
                Button::new("retry-upgrade-preview")
                    .label(tr(cx, "instances.upgrade.retry-preview"))
                    .on_click(cx.listener(|view, _, window, cx| view.retry_preview(window, cx)))
            }))
            .when(review, |buttons| {
                buttons
                    .child(
                        Button::new("change-upgrade-target")
                            .label(tr(cx, "instances.upgrade.back"))
                            .on_click(cx.listener(|view, _, _, cx| view.choose_target(cx))),
                    )
                    .child(
                        Button::new("confirm-instance-upgrade")
                            .primary()
                            .label(tr(cx, "instances.upgrade.create-copy"))
                            .on_click(
                                cx.listener(|view, _, window, cx| view.apply(false, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("confirm-in-place-upgrade")
                            .label(tr(cx, "instances.upgrade.in-place"))
                            .on_click(
                                cx.listener(|view, _, window, cx| view.apply(true, window, cx)),
                            ),
                    )
            })
    }

    fn choose_target(&mut self, cx: &mut Context<'_, Self>) {
        self.phase = Phase::Choose(None);
        cx.notify();
    }

    fn review(
        plan: &InstanceUpgradePlan,
        name: &str,
        target: &str,
        cx: &mut Context<'_, UpgradeEditor>,
    ) -> impl IntoElement + use<> {
        let summary = interpolate(
            tr(cx, "instances.upgrade.summary"),
            &[("name", name), ("target", target)],
        );
        v_flex()
            .gap_3()
            .child(Label::new(summary))
            .child(Label::new(tr(cx, "instances.upgrade.copy-explanation")).text_sm())
            .when(plan.catalog_incomplete(), |column| {
                column.child(Label::new(tr(cx, "instances.upgrade.preview-partial")).text_sm())
            })
            .when(!plan.mods().is_empty(), |column| {
                column.child(
                    v_flex()
                        .id("instance-upgrade-mods")
                        .gap_2()
                        .max_h(rems(16.0))
                        .overflow_y_scroll()
                        .children(plan.mods().iter().map(|item| Self::mod_row(item, cx))),
                )
            })
    }

    fn mod_row(
        item: &InstanceUpgradeMod,
        cx: &mut Context<'_, UpgradeEditor>,
    ) -> impl IntoElement + use<> {
        let action = match item.action() {
            InstanceUpgradeModAction::Keep if item.keeps_unverified() => {
                tr(cx, "instances.upgrade.mod-kept-unverified").to_owned()
            }
            InstanceUpgradeModAction::Keep => tr(cx, "instances.upgrade.mod-keep").to_owned(),
            InstanceUpgradeModAction::Replace(version) if item.is_overridden() => interpolate(
                tr(cx, "instances.upgrade.mod-replace-unverified"),
                &[("version", version)],
            ),
            InstanceUpgradeModAction::Replace(version) => interpolate(
                tr(cx, "instances.upgrade.mod-replace"),
                &[("version", version)],
            ),
            InstanceUpgradeModAction::Disable(reason) => tr(cx, disable_key(reason)).to_owned(),
        };
        let path = item.path();
        let override_button = Self::blocker_override(item, cx);
        v_flex()
            .gap_1()
            .child(
                Label::new(path.to_owned())
                    .id(ElementId::Name(format!("upgrade-mod-path:{path}").into()))
                    .text_sm(),
            )
            .child(
                Label::new(action)
                    .id(ElementId::Name(format!("upgrade-mod-action:{path}").into()))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .children(override_button)
    }

    fn blocker_override(
        item: &InstanceUpgradeMod,
        cx: &mut Context<'_, UpgradeEditor>,
    ) -> Option<Button> {
        let keep = item.is_overridden();
        if !keep && !matches!(item.action(), InstanceUpgradeModAction::Disable(_)) {
            return None;
        }
        let path = item.path().to_owned();
        let label = if keep {
            "instances.upgrade.mod-restore-recommendation"
        } else {
            "instances.upgrade.mod-keep-anyway"
        };
        Some(
            Button::new(ElementId::Name(
                format!("upgrade-mod-override:{path}").into(),
            ))
            .label(tr(cx, label))
            .small()
            .ghost()
            .self_start()
            .on_click(cx.listener(move |editor, _, _, cx| editor.set_blocker(&path, !keep, cx))),
        )
    }

    fn set_blocker(&mut self, path: &str, keep: bool, cx: &mut Context<'_, Self>) {
        if let Phase::Review { plan, .. } = &mut self.phase {
            Arc::make_mut(plan).set_keep_unverified(path, keep);
            cx.notify();
        }
    }
}

impl Render for UpgradeEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let review = matches!(self.phase, Phase::Review { .. });
        let retry = matches!(&self.phase, Phase::Review { plan, .. } if plan.catalog_incomplete());
        let actions = (!self.applying()).then(|| Self::upgrade_actions(review, retry, cx));
        v_flex().gap_4().child(self.body(cx)).children(actions)
    }
}

fn run_upgrade(
    service: DesktopInstanceUpgrade,
    plan: &InstanceUpgradePlan,
    name: String,
    mode: InstanceUpgradeMode,
    options: DownloadOptions,
    progress: mpsc::UnboundedSender<InstanceUpgradeProgress>,
) -> Result<PathBuf, String> {
    service.upgrade(plan, name, mode, options, |stage| {
        if progress.unbounded_send(stage).is_err() {
            tracing::debug!("upgrade progress receiver closed");
        }
    })
}

fn disable_key(reason: InstanceUpgradeModReason) -> &'static str {
    match reason {
        InstanceUpgradeModReason::Vanilla => "instances.upgrade.mod-vanilla",
        InstanceUpgradeModReason::Unidentified => "instances.upgrade.mod-unidentified",
        InstanceUpgradeModReason::CatalogUnavailable => "instances.upgrade.mod-offline",
        InstanceUpgradeModReason::NoCompatibleDownload => "instances.upgrade.mod-incompatible",
        InstanceUpgradeModReason::DependencyConflict => "instances.upgrade.mod-dependency",
    }
}

fn progress_key(stage: InstanceUpgradeProgress) -> &'static str {
    match stage {
        InstanceUpgradeProgress::Copying => "instances.upgrade.copying",
        InstanceUpgradeProgress::PreparingMods => "instances.upgrade.preparing-mods",
        InstanceUpgradeProgress::InstallingGame => "instances.upgrade.installing",
        InstanceUpgradeProgress::Publishing => "instances.upgrade.publishing",
    }
}

fn target_label(game: &Game) -> String {
    let Some(loader) = &game.loader else {
        return game.minecraft.clone();
    };
    match &loader.version {
        Some(version) => format!("{} · {} {version}", game.minecraft, loader.kind),
        None => format!("{} · {}", game.minecraft, loader.kind),
    }
}
