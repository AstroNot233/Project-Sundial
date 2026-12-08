// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, Label};
use axlauncher_ui::{
    App, ConfirmationKind, Context, Dialog, DialogFooter, Entity, WeakEntity, Window, WindowExt,
    open_quiet_confirmation, open_quiet_dialog, primary_button, px, secondary_button, v_flex,
};

use crate::i18n::{interpolate, tr};
use crate::modpacks::ManualDownloads;
use crate::modpacks::{
    attempts::{AttemptKey, ModpackAttempts, Phase},
    options_list::{ToggleOption, option_rows, options_header},
    review::{ReviewAction, open_review},
};

use super::{RootView, update_root};

/// The option list scrolls within the decision dialog at this height.
const OPTIONS_HEIGHT: axlauncher_ui::Pixels = px(360.);

impl RootView {
    pub(in crate::panel) fn open_pack_review(
        &self,
        key: AttemptKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.modpack_attempts.read(cx).get(key) else {
            return;
        };
        let Phase::Review { review, .. } = &attempt.phase else {
            return;
        };
        let root = cx.entity().downgrade();
        let apply = Rc::new(move |action, cx: &mut App| apply_review(&root, key, action, cx));
        open_review(
            attempt.name().unwrap_or_default().to_owned(),
            review.clone(),
            apply,
            window,
            cx,
        );
    }

    fn handle_pack_review(
        &self,
        key: AttemptKey,
        action: ReviewAction,
        cx: &mut Context<'_, Self>,
    ) {
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        self.modpack_attempts
            .update(cx, |attempts, cx| match action {
                ReviewAction::Cancel => attempts.abandon(key, cx),
                ReviewAction::EditOptions => {
                    attempts.reviewing(key, None, options, &self.events, cx)
                }
                ReviewAction::Confirm(decision) => {
                    attempts.reviewing(key, Some(decision), options, &self.events, cx)
                }
            });
    }

    pub(in crate::panel) fn open_pack_files(
        &self,
        key: AttemptKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(attempt) = self.modpack_attempts.read(cx).get(key) else {
            return;
        };
        let Some(manual) = attempt.manual().cloned() else {
            return;
        };
        let can_skip = attempt.upgrade.is_none();
        let root = cx.entity().downgrade();
        let update = move |action, cx: &mut App| update_pack_files(&root, key, action, cx);
        open_quiet_dialog(window, cx, move |dialog, _, cx| {
            files_dialog(dialog, &manual, can_skip, update.clone(), cx)
        });
    }

    fn handle_pack_files(&self, key: AttemptKey, action: FileAction, cx: &mut Context<'_, Self>) {
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        self.modpack_attempts
            .update(cx, |attempts, cx| match action {
                FileAction::Continue => attempts.continue_files(key, options, &self.events, cx),
                FileAction::Skip => attempts.skip_files(key, options, &self.events, cx),
                FileAction::Abandon => attempts.abandon(key, cx),
            });
    }
    pub(in crate::panel) fn open_pack_options(
        &self,
        key: AttemptKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self
            .modpack_attempts
            .read(cx)
            .get(key)
            .is_some_and(|attempt| matches!(attempt.phase, Phase::NeedsOptions { .. }))
        {
            return;
        }
        let attempts = self.modpack_attempts.clone();
        let root = cx.entity().downgrade();
        open_quiet_dialog(window, cx, move |dialog, window, cx| {
            options_dialog(dialog, &attempts, &root, key, window, cx)
        });
    }

    pub(super) fn continue_pack_options(&self, key: AttemptKey, cx: &mut Context<'_, Self>) {
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.continue_options(key, options, &self.events, cx)
        });
        self.discover
            .update(cx, |discover, cx| discover.focus_pack_options(None, cx));
    }
}

fn apply_review(root: &WeakEntity<RootView>, key: AttemptKey, action: ReviewAction, cx: &mut App) {
    update_root(root, cx, |view, cx| {
        view.handle_pack_review(key, action, cx)
    });
}

fn update_pack_files(
    root: &WeakEntity<RootView>,
    key: AttemptKey,
    action: FileAction,
    cx: &mut App,
) {
    update_root(root, cx, |view, cx| view.handle_pack_files(key, action, cx));
}

fn files_dialog(
    dialog: Dialog,
    manual: &Entity<ManualDownloads>,
    can_skip: bool,
    update: impl Fn(FileAction, &mut App) + Clone + 'static,
    cx: &mut App,
) -> Dialog {
    let rows = ManualDownloads::catalog_rows(manual, cx);
    let state = manual.read(cx);
    let picking = state.picking();
    let submit = update.clone();
    let confirm = primary_button(
        "modpack-manual-continue",
        picking || !state.has_selection(),
        cx,
    )
    .label(tr(cx, "modpacks.continue"))
    .on_click(move |_, window, cx| {
        window.close_dialog(cx);
        submit(FileAction::Continue, cx);
    });
    dialog
        .title(tr(cx, "modpacks.manual.files"))
        .child(dialog_description(tr(cx, "modpack-manual.description"), cx))
        .child(
            v_flex()
                .id("modpack-manual-rows")
                .max_h(OPTIONS_HEIGHT)
                .overflow_y_scroll()
                .children(rows),
        )
        .footer(
            DialogFooter::new()
                .children(
                    can_skip.then(|| {
                        manual_confirmation(FileAction::Skip, picking, update.clone(), cx)
                    }),
                )
                .child(manual_confirmation(
                    FileAction::Abandon,
                    picking,
                    update,
                    cx,
                ))
                .child(confirm),
        )
}

fn options_dialog(
    dialog: Dialog,
    attempts: &Entity<ModpackAttempts>,
    root: &WeakEntity<RootView>,
    key: AttemptKey,
    window: &mut Window,
    cx: &mut App,
) -> Dialog {
    let Some(attempt) = attempts.read(cx).get(key) else {
        return dialog;
    };
    let Phase::NeedsOptions {
        options, selected, ..
    } = &attempt.phase
    else {
        return dialog;
    };
    let name = attempt.name().unwrap_or_default();
    let description = interpolate(
        tr(cx, "modpack-options.dialog-description"),
        &[("name", name), ("count", &options.len().to_string())],
    );
    let label = interpolate(
        tr(cx, "modpack-options.continue"),
        &[("count", &selected.len().to_string())],
    );
    let body = option_body(attempts, key, window, cx);
    let root = root.clone();
    let later = secondary_button("modpack-options-later", false, cx)
        .label(tr(cx, "modpack-options.later"))
        .on_click(|_, window, cx| window.close_dialog(cx));
    let confirm = primary_button("modpack-options-confirm", false, cx)
        .label(label)
        .on_click(move |_, window, cx| {
            update_root(&root, cx, |view, cx| view.continue_pack_options(key, cx));
            window.close_dialog(cx);
        });
    dialog
        .title(tr(cx, "modpack-options.dialog-title"))
        .child(dialog_description(description, cx))
        .child(body)
        .footer(DialogFooter::new().child(later).child(confirm))
}

fn dialog_description(
    message: impl Into<axlauncher_ui::SharedString>,
    cx: &App,
) -> impl IntoElement {
    Label::new(message.into())
        .text_sm()
        .text_color(cx.theme().muted_foreground)
}

#[derive(Clone, Copy)]
enum FileAction {
    Continue,
    Skip,
    Abandon,
}

fn manual_confirmation(
    action: FileAction,
    disabled: bool,
    update: impl Fn(FileAction, &mut App) + Clone + 'static,
    cx: &App,
) -> axlauncher_ui::Button {
    let (id, kind, label, title, description) = match action {
        FileAction::Abandon => (
            "modpack-manual-abandon",
            ConfirmationKind::Destructive,
            "modpack-manual.abandon",
            "modpack-manual.abandon-title",
            "modpack-manual.abandon-description",
        ),
        _ => (
            "modpack-manual-skip",
            ConfirmationKind::Standard,
            "modpack-manual.skip",
            "modpack-manual.skip-title",
            "modpack-manual.skip-description",
        ),
    };
    secondary_button(id, disabled, cx)
        .label(tr(cx, label))
        .on_click(move |_, window, cx| {
            let update = update.clone();
            open_quiet_confirmation(
                window,
                cx,
                kind,
                tr(cx, title),
                tr(cx, description),
                (tr(cx, "modpacks.cancel"), tr(cx, label)),
                move |window, cx| {
                    window.close_dialog(cx);
                    update(action, cx);
                },
            );
        })
}

fn option_body(
    attempts: &Entity<ModpackAttempts>,
    key: AttemptKey,
    window: &mut Window,
    cx: &mut App,
) -> axlauncher_ui::Div {
    let Some(Phase::NeedsOptions {
        options, selected, ..
    }) = attempts.read(cx).get(key).map(|attempt| &attempt.phase)
    else {
        return v_flex();
    };
    let (options, selected) = (options.clone(), selected.clone());
    let ids: BTreeSet<_> = options
        .iter()
        .map(|option| option.id().to_owned())
        .collect();
    let all_attempts = attempts.clone();
    let header = options_header(
        selected.len(),
        options.len(),
        move |checked, _, cx| {
            let next = if checked {
                ids.clone()
            } else {
                BTreeSet::new()
            };
            all_attempts.update(cx, |attempts, cx| attempts.set_options(key, next, cx));
        },
        window,
        cx,
    );
    let row_attempts = attempts.clone();
    let toggle: ToggleOption = Rc::new(move |id, checked, _, cx| {
        row_attempts.update(cx, |attempts, cx| {
            attempts.toggle_option(key, id, checked, cx)
        })
    });
    let rows = option_rows(&options, &selected, false, toggle, window, cx);
    v_flex().gap_2().child(header).child(
        v_flex()
            .id("modpack-options-dialog-rows")
            .max_h(OPTIONS_HEIGHT)
            .overflow_y_scroll()
            .children(rows),
    )
}
