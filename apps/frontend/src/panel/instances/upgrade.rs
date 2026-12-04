// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Version selection, preview, and progress for a whole-instance upgrade.

use std::{path::PathBuf, sync::Arc};

use axlauncher_core::desktop::{
    content::ContentInstance,
    data::GameSelection,
    events::DesktopEvents,
    installation::{
        DesktopInstanceUpgrade, InstanceUpgradeMode, InstanceUpgradePlan, InstanceUpgradeProgress,
    },
    instance_model::Instance,
    settings::{DownloadOptions, SettingsSnapshot},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, AsyncWindowContext, Button, ButtonVariants, Context, Disableable, ElementId, Entity,
    Sizable, Task, WeakEntity, Window, WindowExt, rems,
};
use futures::{StreamExt, channel::mpsc};

use crate::i18n::{interpolate, tr};
use crate::panel::profile_creation::{ProfileCreation, ProfileRequested};

use super::RootView;

mod view;

impl RootView {
    pub(super) fn instance_upgrade_button(
        &self,
        entry: &Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let game = DesktopInstanceUpgrade::source_game(entry)?;
        let service = DesktopInstanceUpgrade::new(self.paths.clone()?, &self.events);
        let source = entry.content_instance()?;
        let name = entry.name().to_owned();
        let directory = entry.location().directory();
        Some(
            Button::new(ElementId::Name(
                format!("upgrade:{}", directory.display()).into(),
            ))
            .label(tr(cx, "instances.upgrade.open"))
            .small()
            .ghost()
            .disabled(self.instance_files_busy(directory))
            .on_click(cx.listener(move |view, _, window, cx| {
                let options = SettingsSnapshot::download_options(view.settings.as_ref());
                open(
                    service.clone(),
                    source.clone(),
                    name.clone(),
                    &game,
                    (options, view.events.clone()),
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
    game: &GameSelection,
    (options, events): (DownloadOptions, DesktopEvents),
    window: &mut Window,
    cx: &mut App,
) {
    let title = interpolate(tr(cx, "instances.upgrade.title"), &[("name", &name)]);
    let copy_name = interpolate(tr(cx, "instances.upgrade.copy-name"), &[("name", &name)]);
    let backup_name = interpolate(tr(cx, "instances.upgrade.backup-name"), &[("name", &name)]);
    let width = rems(42.0).to_pixels(window.rem_size());
    let form = cx.new(|cx| {
        let mut form = ProfileCreation::new(true, options.clone(), events, window, cx);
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
        target: GameSelection,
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
        request: &ProfileRequested,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(self.phase, Phase::Choose(_)) {
            return;
        }
        self.start_preview(request.name.clone(), request.game.clone(), window, cx);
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
        target: GameSelection,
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

    fn finish_preview(
        view: WeakEntity<UpgradeEditor>,
        cx: &mut AsyncWindowContext,
        result: Result<InstanceUpgradePlan, String>,
        name: String,
        target: GameSelection,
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

    fn choose_target(&mut self, cx: &mut Context<'_, Self>) {
        self.phase = Phase::Choose(None);
        cx.notify();
    }

    fn set_blocker(&mut self, path: &str, keep: bool, cx: &mut Context<'_, Self>) {
        if let Phase::Review { plan, .. } = &mut self.phase {
            Arc::make_mut(plan).set_keep_unverified(path, keep);
            cx.notify();
        }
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
