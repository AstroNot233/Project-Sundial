// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::modpacks::{ModpackOptionView, ModpackTerminalOutcome};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Context, Div, IntoElement, NoteTone, ProgressState, TagKind, Window, cart_art,
    cart_hint, cart_install_button, cart_list, cart_list_header, cart_list_title,
    cart_progress_row, cart_remove_button, cart_row_name, cart_row_status,
    compact_secondary_button, div, h_flex, quiet_progress, tag, v_flex,
};

use crate::discover::DiscoverEvent;
use crate::i18n::{interpolate, tr};
use crate::modpacks::{
    attempts::{Attempt, AttemptKey, DiscoverPack, Phase},
    options_list::{ToggleOption, option_rows, options_header},
};

use super::{Discover, icon_image};

impl Discover {
    pub(super) fn focused_options(&self, cx: &App) -> Option<AttemptKey> {
        let key = self.modpack.focused?;
        matches!(
            self.modpack.attempts.read(cx).get(key)?.phase,
            Phase::NeedsOptions { .. }
        )
        .then_some(key)
    }

    pub(super) fn pack_task_list(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let options = self
            .focused_options(cx)
            .and_then(|key| self.pack_options(key, window, cx));
        let tasks = self.pack_task_rows(window, cx);
        let hint = (tasks.is_none() && options.is_none())
            .then(|| cart_hint(tr(cx, "modpack-panel.list-empty"), cx));
        cart_list(cx).min_h_0().child(
            v_flex()
                .id("modpack-panel-list")
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.modpack.scroll)
                .children(options)
                .children(tasks)
                .children(hint),
        )
    }

    fn pack_options(
        &self,
        key: AttemptKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (options, selected) = self.option_selection(key, cx)?;
        let all = options
            .iter()
            .map(|option| option.id().to_owned())
            .collect::<BTreeSet<_>>();
        let view = cx.entity().downgrade();
        let header = options_header(
            selected.len(),
            options.len(),
            move |checked, _, cx| {
                select_all(&view, key, &all, checked, cx);
            },
            window,
            cx,
        );
        let view = cx.entity().downgrade();
        let toggle: ToggleOption = Rc::new(move |id, checked, _, cx| {
            emit(
                &view,
                DiscoverEvent::ToggleOption(key, id.to_owned(), checked),
                cx,
            )
        });
        let rows = option_rows(&options, &selected, false, toggle, window, cx);
        let label = interpolate(
            tr(cx, "modpack-options.continue"),
            &[("count", &selected.len().to_string())],
        );
        let action = cart_install_button("modpack-options-continue", label, false, cx)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::ChooseOptions(key))));
        Some(
            v_flex()
                .child(cart_list_header().child(header))
                .children(rows)
                .child(div().px_4().py_3().child(h_flex().child(action))),
        )
    }

    fn option_selection(
        &self,
        key: AttemptKey,
        cx: &App,
    ) -> Option<(Vec<ModpackOptionView>, BTreeSet<String>)> {
        match &self.modpack.attempts.read(cx).get(key)?.phase {
            Phase::NeedsOptions {
                options, selected, ..
            } => Some((options.clone(), selected.clone())),
            _ => None,
        }
    }

    fn pack_task_rows(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<Div> {
        let registry = self.modpack.attempts.clone();
        let count = registry
            .read(cx)
            .iter()
            .filter(|(_, attempt)| attempt.discover.is_some())
            .count();
        if count == 0 {
            return None;
        }
        let images = self.renderer.images(cx);
        let tasks = registry
            .read(cx)
            .iter()
            .filter_map(|(key, attempt)| {
                let origin = attempt.discover.as_ref()?;
                let (state, tone, status) = task_status(attempt, cx);
                let action = task_action(key, attempt, origin, cx);
                Some((key, origin.clone(), state, tone, status, action))
            })
            .collect::<Vec<_>>();
        let rows = tasks
            .into_iter()
            .enumerate()
            .map(|(index, (key, origin, state, tone, status, action))| {
                let icon = icon_image(origin.icon_url.as_deref(), &images, window, cx);
                task_row(index, key, &origin, (state, tone, status), icon, action, cx)
            })
            .collect::<Vec<_>>();
        Some(
            v_flex()
                .child(
                    cart_list_header().child(
                        h_flex()
                            .gap_2p5()
                            .child(cart_list_title(tr(cx, "modpack-attempt.title"), cx))
                            .child(tag(
                                "modpack-attempt-count",
                                TagKind::Count,
                                count.to_string(),
                                cx,
                            )),
                    ),
                )
                .children(rows),
        )
    }
}

fn select_all(
    view: &axlauncher_ui::WeakEntity<Discover>,
    key: AttemptKey,
    all: &BTreeSet<String>,
    checked: bool,
    cx: &mut App,
) {
    let selected = if checked {
        all.clone()
    } else {
        BTreeSet::new()
    };
    emit(view, DiscoverEvent::UpdateOptions(key, selected), cx);
}

fn emit(view: &axlauncher_ui::WeakEntity<Discover>, event: DiscoverEvent, cx: &mut App) {
    if let Err(error) = view.update(cx, |_, cx| cx.emit(event)) {
        tracing::debug!(%error, "modpack action arrived after Discover closed");
    }
}

fn task_row(
    index: usize,
    key: AttemptKey,
    origin: &DiscoverPack,
    (state, tone, status): (ProgressState, NoteTone, String),
    art: AnyElement,
    action: AnyElement,
    cx: &App,
) -> AnyElement {
    let id = key.element_index();
    cart_progress_row(("modpack-attempt", id), index, cx)
        .child(cart_art(cx).child(art))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(cart_row_name(
                    format!("{} {}", origin.name, origin.version_label),
                    cx,
                ))
                .child(
                    quiet_progress(("modpack-attempt-progress", id), status.clone(), state, cx)
                        .w_full(),
                )
                .child(cart_row_status(status, tone, cx)),
        )
        .child(action)
        .into_any_element()
}

fn task_status(attempt: &Attempt, cx: &App) -> (ProgressState, NoteTone, String) {
    let last = attempt.last_percent.unwrap_or_default();
    match &attempt.phase {
        Phase::Running { progress, .. } => (
            progress
                .percent()
                .map_or(ProgressState::Indeterminate, ProgressState::Determinate),
            NoteTone::Muted,
            progress.message(cx),
        ),
        Phase::NeedsOptions { options, .. } => (
            ProgressState::Determinate(last),
            NoteTone::Accent,
            interpolate(
                tr(cx, "modpack-attempt.needs-options"),
                &[("count", &options.len().to_string())],
            ),
        ),
        Phase::NeedsFiles { manual, .. } => (
            ProgressState::Determinate(last),
            NoteTone::Accent,
            interpolate(
                tr(cx, "modpack-attempt.needs-files"),
                &[("count", &manual.read(cx).pending_count().to_string())],
            ),
        ),
        Phase::Retry { error, .. } => (
            ProgressState::Error(Some(last)),
            NoteTone::Danger,
            error
                .clone()
                .unwrap_or_else(|| tr(cx, "modpacks.progress.failed").into()),
        ),
        Phase::Review { .. } => (
            ProgressState::Determinate(last),
            NoteTone::Accent,
            tr(cx, "downloads.review-status").into(),
        ),
        Phase::Finished(outcome) => finished_status(outcome, last, cx),
    }
}

fn finished_status(
    outcome: &ModpackTerminalOutcome,
    last: f32,
    cx: &App,
) -> (ProgressState, NoteTone, String) {
    match outcome {
        ModpackTerminalOutcome::Installed { .. } => (
            ProgressState::Success,
            NoteTone::Success,
            tr(cx, "modpack-attempt.installed").into(),
        ),
        ModpackTerminalOutcome::Failed { reason } => (
            ProgressState::Error(Some(last)),
            NoteTone::Danger,
            reason.clone(),
        ),
        _ => (
            ProgressState::Error(None),
            NoteTone::Muted,
            tr(cx, "modpacks.progress.cancelled").into(),
        ),
    }
}

fn task_action(
    key: AttemptKey,
    attempt: &Attempt,
    origin: &DiscoverPack,
    cx: &Context<'_, Discover>,
) -> AnyElement {
    let id = key.element_index();
    match &attempt.phase {
        Phase::Running { .. } => cart_remove_button(
            ("modpack-attempt-cancel", id),
            interpolate(tr(cx, "modpack-attempt.cancel"), &[("name", &origin.name)]),
            cx,
        )
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::CancelAttempt(key)))),
        Phase::NeedsOptions { .. } => {
            compact_secondary_button(("modpack-attempt-options", id), false, cx)
                .label(tr(cx, "modpack-attempt.choose"))
                .on_click(cx.listener(move |view, _, _, cx| view.focus_pack_options(Some(key), cx)))
        }
        Phase::NeedsFiles { .. } => {
            compact_secondary_button(("modpack-attempt-files", id), false, cx)
                .label(tr(cx, "modpack-attempt.resolve"))
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::OpenManualFiles(key))),
                )
        }
        Phase::Retry { .. } => compact_secondary_button(("modpack-attempt-retry", id), false, cx)
            .label(tr(cx, "modpacks.retry"))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::RetryAttempt(key)))),
        Phase::Finished(_) => cart_remove_button(
            ("modpack-attempt-dismiss", id),
            tr(cx, "modpack-attempt.dismiss"),
            cx,
        )
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::DismissAttempt(key)))),
        Phase::Review { .. } => return axlauncher_ui::div().into_any_element(),
    }
    .into_any_element()
}
