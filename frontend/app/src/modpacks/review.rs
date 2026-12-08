// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::modpacks::{
    PackReviewGroup, PackReviewRow, PackUpgradeReview, ReviewDecision,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, CheckboxState, Context, DialogFooter, Div, ElementId, Icon, IconName,
    IntoElement, NoteTone, QuietTabs, Render, TagKind, Window, WindowExt, cart_list_title,
    cart_note, cart_row, cart_row_name, cart_row_text, compact_secondary_button, h_flex,
    open_quiet_dialog, primary_button, px, quiet_checkbox, secondary_button, tag, v_flex,
};

use super::options_list::{check_state, option_rows};
use crate::i18n::{interpolate, tr};

pub(crate) enum ReviewAction {
    Cancel,
    EditOptions,
    Confirm(ReviewDecision),
}

type ApplyReview = Rc<dyn Fn(ReviewAction, &mut App)>;

pub(crate) fn open_review(
    name: String,
    review: PackUpgradeReview,
    apply: ApplyReview,
    window: &mut Window,
    cx: &mut App,
) {
    let state = cx.new(|_| ReviewDialog {
        review,
        decision: ReviewDecision::default(),
        apply: apply.clone(),
    });
    open_quiet_dialog(window, cx, move |dialog, _, cx| {
        let (from, to) = state.read(cx).review.versions();
        let description = interpolate(
            tr(cx, "modpack-upgrade.description"),
            &[("name", &name), ("from", from), ("to", to)],
        );
        let cancel = apply.clone();
        let confirm = apply.clone();
        let selection = state.clone();
        dialog
            .title(tr(cx, "modpack-upgrade.title"))
            .child(cart_note(description, NoteTone::Muted, None, cx))
            .child(state.clone())
            .footer(
                DialogFooter::new()
                    .child(
                        secondary_button("modpack-upgrade-cancel", false, cx)
                            .label(tr(cx, "modpacks.cancel"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                cancel(ReviewAction::Cancel, cx);
                            }),
                    )
                    .child(
                        primary_button("modpack-upgrade-confirm", false, cx)
                            .label(tr(cx, "modpack-upgrade.confirm"))
                            .on_click(move |_, window, cx| {
                                let decision = selection.read(cx).decision.clone();
                                window.close_dialog(cx);
                                confirm(ReviewAction::Confirm(decision), cx);
                            }),
                    ),
            )
    });
}

struct ReviewDialog {
    review: PackUpgradeReview,
    decision: ReviewDecision,
    apply: ApplyReview,
}

const GROUPS: [(PackReviewGroup, &str); 7] = [
    (PackReviewGroup::Conflict, "modpack-upgrade.group.conflict"),
    (
        PackReviewGroup::Reinstall,
        "modpack-upgrade.group.reinstall",
    ),
    (
        PackReviewGroup::ReplaceUser,
        "modpack-upgrade.group.replace-user",
    ),
    (
        PackReviewGroup::Incompatible,
        "modpack-upgrade.group.incompatible",
    ),
    (PackReviewGroup::Update, "modpack-upgrade.group.update"),
    (PackReviewGroup::Add, "modpack-upgrade.group.add"),
    (PackReviewGroup::Remove, "modpack-upgrade.group.remove"),
];

impl Render for ReviewDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let groups = self.groups(cx);
        let option_summary = self.options(window, cx);
        v_flex()
            .gap_3()
            .children(self.game_note(cx))
            .child(
                v_flex()
                    .id("modpack-upgrade-rows")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .children(groups)
                    .child(cart_note(
                        interpolate(
                            tr(cx, "modpack-upgrade.unchanged"),
                            &[("count", &self.review.unchanged().to_string())],
                        ),
                        NoteTone::Muted,
                        None,
                        cx,
                    ))
                    .children(option_summary),
            )
            .child(self.backup(window, cx))
    }
}

impl ReviewDialog {
    fn backup(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let keep = self.decision.keeps_backup();
        let change = cx.listener(|view, keep: &bool, _, cx| {
            view.decision.set_keep_backup(*keep);
            cx.notify();
        });
        backup_control(
            keep,
            move |keep, window, cx| change(&keep, window, cx),
            window,
            cx,
        )
    }

    fn game_note(&self, cx: &App) -> Option<Div> {
        let change = self.review.game_change()?;
        let (old_mc, new_mc) = change.minecraft();
        let (old_loader, new_loader) = change.loaders();
        let vanilla = tr(cx, "modpacks.vanilla");
        let text = interpolate(
            tr(cx, "modpack-upgrade.game-change"),
            &[
                ("old-mc", old_mc),
                ("new-mc", new_mc),
                ("old-loader", old_loader.unwrap_or(vanilla)),
                ("new-loader", new_loader.unwrap_or(vanilla)),
            ],
        );
        Some(cart_note(
            text,
            NoteTone::Accent,
            Some(Icon::new(IconName::Info)),
            cx,
        ))
    }

    fn groups(&self, cx: &Context<'_, Self>) -> Vec<Div> {
        review_groups(self.review.rows())
            .map(|(label, rows)| self.group(label, rows, cx))
            .collect()
    }

    fn group(&self, label: &'static str, rows: Vec<&PackReviewRow>, cx: &Context<'_, Self>) -> Div {
        let heading = h_flex()
            .h(px(32.))
            .gap_2()
            .child(cart_list_title(tr(cx, label), cx))
            .child(tag(
                ElementId::Name(format!("modpack-upgrade-count:{label}").into()),
                TagKind::Count,
                rows.len().to_string(),
                cx,
            ));
        v_flex().child(heading).children(
            rows.into_iter()
                .enumerate()
                .map(|(index, row)| self.row(row, label, index, cx)),
        )
    }

    fn row(
        &self,
        row: &PackReviewRow,
        group: &str,
        index: usize,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let path = row.path();
        let name = path.rsplit('/').next().unwrap_or(path);
        let detail = row_detail(row, cx);
        let id = format!("{group}:{path}");
        cart_row(
            ElementId::Name(format!("modpack-upgrade-row:{id}").into()),
            index,
            cx,
        )
        .child(cart_row_text(
            cart_row_name(name.to_owned(), cx),
            detail,
            cx,
        ))
        .children(self.row_decision(row, id, cx))
        .into_any_element()
    }

    fn row_decision(
        &self,
        row: &PackReviewRow,
        id: String,
        cx: &Context<'_, Self>,
    ) -> Option<QuietTabs> {
        let path = row.path().to_owned();
        let conflict = match row.group() {
            PackReviewGroup::Conflict => true,
            PackReviewGroup::Incompatible => false,
            _ => return None,
        };
        let set: fn(&mut ReviewDecision, &str, bool) = if conflict {
            ReviewDecision::set_use_pack
        } else {
            ReviewDecision::set_keep_incompatible
        };
        Some(
            resolution_tabs(conflict, &path, &self.decision, &id, cx).on_change(cx.listener(
                move |view, index: &usize, _, cx| {
                    set(&mut view.decision, &path, *index == 1);
                    cx.notify();
                },
            )),
        )
    }

    fn options(&self, window: &mut Window, cx: &mut App) -> Option<Div> {
        let (options, selected) = self.review.options();
        if options.is_empty() {
            return None;
        }
        let apply = self.apply.clone();
        let rows = option_rows(
            options,
            selected,
            true,
            Rc::new(|_, _, _, _| {}),
            window,
            cx,
        );
        Some(
            v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .child(cart_list_title(tr(cx, "modpack-options.title"), cx))
                        .child(
                            compact_secondary_button("modpack-upgrade-edit-options", false, cx)
                                .label(tr(cx, "modpack-upgrade.edit-options"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    apply(ReviewAction::EditOptions, cx);
                                }),
                        ),
                )
                .children(rows),
        )
    }
}

fn backup_control(
    keep: bool,
    apply: impl Fn(bool, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let checkbox = quiet_checkbox(
        "modpack-upgrade-backup",
        tr(cx, "modpack-upgrade.keep-backup"),
        check_state(keep),
        false,
        window,
        cx,
    )
    .on_change(move |state, _, window, cx| apply(state == CheckboxState::Checked, window, cx));
    v_flex().gap_1().child(checkbox).child(cart_note(
        tr(cx, "modpack-upgrade.backup-note"),
        NoteTone::Muted,
        None,
        cx,
    ))
}

fn review_groups(
    rows: &[PackReviewRow],
) -> impl Iterator<Item = (&'static str, Vec<&PackReviewRow>)> {
    GROUPS.into_iter().filter_map(|(group, label)| {
        let matches: Vec<_> = rows.iter().filter(|row| row.group() == group).collect();
        (!matches.is_empty()).then_some((label, matches))
    })
}

fn resolution_tabs(
    conflict: bool,
    path: &str,
    decision: &ReviewDecision,
    id: &str,
    cx: &App,
) -> QuietTabs {
    let (first, second, selected) = if conflict {
        (
            "modpack-upgrade.keep-mine",
            "modpack-upgrade.use-pack",
            decision.uses_pack(path),
        )
    } else {
        (
            "modpack-upgrade.disable",
            "modpack-upgrade.keep",
            decision.keeps_incompatible(path),
        )
    };
    QuietTabs::segmented(ElementId::Name(
        format!("modpack-upgrade-resolve:{id}").into(),
    ))
    .tab(None, tr(cx, first))
    .tab(None, tr(cx, second))
    .selected_index(usize::from(selected))
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/review.rs"]
mod tests;

fn row_detail(row: &PackReviewRow, cx: &App) -> String {
    let key = match row.group() {
        PackReviewGroup::Conflict => "modpack-upgrade.conflict-modified",
        PackReviewGroup::Reinstall => "modpack-upgrade.reinstall-detail",
        PackReviewGroup::ReplaceUser => "modpack-upgrade.replace-user-detail",
        PackReviewGroup::Incompatible => "modpack-upgrade.incompatible-detail",
        PackReviewGroup::Remove => "modpack-upgrade.remove-detail",
        PackReviewGroup::Update | PackReviewGroup::Add => {
            return row
                .previous()
                .filter(|previous| *previous != row.path())
                .map_or_else(
                    || row.path().to_owned(),
                    |previous| format!("{previous} → {}", row.path()),
                );
        }
    };
    tr(cx, key).to_owned()
}
