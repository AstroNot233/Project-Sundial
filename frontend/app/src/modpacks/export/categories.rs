// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The first step: choose whole categories, packs and worlds.

use std::ops::Range;

use axlauncher_core::desktop::modpacks::{ExportCategory, ModpackExportSnapshot};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, CheckboxState, Context, Div, NoteTone, WeakEntity, Window, cart_note,
    cart_row, cart_row_name, cart_row_text, div, quiet_row_checkbox, rems, v_flex,
};

use super::{ExportDialog, update};
use crate::byte_size::byte_size;
use crate::i18n::{interpolate, tr};

/// Indents the packs and worlds below their category.
const ENTRY_INDENT: axlauncher_ui::Rems = rems(2.);

impl ExportDialog {
    pub(super) fn categories_step(
        &mut self,
        snapshot: &ModpackExportSnapshot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let mut rows = Vec::new();
        for range in category_ranges(snapshot) {
            let first = rows.len();
            rows.extend(self.category_rows(snapshot, range, first, window, cx));
        }
        v_flex()
            .gap_3()
            .child(cart_note(
                tr(cx, "instance-export.categories-hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
            .child(self.requirements_card(cx))
            .children(empty_note(snapshot, cx))
            .child(v_flex().children(rows))
            .children(protected_note(snapshot, cx))
            .child(self.selection_summary(snapshot, cx))
            .into_any_element()
    }

    fn requirements_card(&self, cx: &Context<'_, Self>) -> Div {
        v_flex()
            .gap_1()
            .child(cart_row_name(self.requirements.clone(), cx))
            .child(cart_note(
                tr(cx, "instance-export.requirements-hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
    }

    fn category_rows(
        &self,
        snapshot: &ModpackExportSnapshot,
        groups: Range<usize>,
        first: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let Some(category) = snapshot
            .groups
            .get(groups.start)
            .map(|group| group.category)
        else {
            return Vec::new();
        };
        let mut rows = vec![GroupRow {
            groups: groups.clone(),
            label: tr(cx, category_key(category)).to_owned(),
            nested: false,
            index: first,
        }];
        if category.splits_by_entry() {
            rows.extend(groups.enumerate().map(|(position, group)| GroupRow {
                groups: group..group + 1,
                label: entry_name(snapshot, group),
                nested: true,
                index: first + 1 + position,
            }));
        }
        rows.into_iter()
            .map(|row| self.group_row(snapshot, row, window, cx))
            .collect()
    }

    fn group_row(
        &self,
        snapshot: &ModpackExportSnapshot,
        row: GroupRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let groups = row.groups;
        let files = snapshot
            .files
            .iter()
            .filter(|file| groups.contains(&file.group));
        let tally = self.draft.tally(files);
        let selected = groups
            .clone()
            .filter(|group| self.draft.has_group(*group))
            .count();
        let state = match selected {
            0 => CheckboxState::Unchecked,
            count if count == groups.len() => CheckboxState::Checked,
            _ => CheckboxState::Indeterminate,
        };
        let detail = interpolate(
            tr(cx, "instance-export.count"),
            &[
                ("selected", &tally.selected.to_string()),
                ("total", &tally.total.to_string()),
                ("size", &byte_size(tally.total_bytes)),
            ],
        );
        let view = cx.entity().downgrade();
        let range = groups.clone();
        let check = quiet_row_checkbox(
            ("instance-export-group", row.index),
            row.label.clone(),
            state,
            false,
            window,
            cx,
        )
        .on_change(move |state, _, _, cx| {
            set_groups(&view, range.clone(), state == CheckboxState::Checked, cx);
        });
        cart_row(("instance-export-group-row", row.index), row.index, cx)
            .items_center()
            .when(row.nested, |line| line.pl(ENTRY_INDENT))
            .child(check)
            .child(cart_row_text(cart_row_name(row.label, cx), detail, cx))
            .into_any_element()
    }

    pub(super) fn selection_summary(
        &self,
        snapshot: &ModpackExportSnapshot,
        cx: &Context<'_, Self>,
    ) -> Div {
        let tally = self.draft.tally(&snapshot.files);
        let text = interpolate(
            tr(cx, "instance-export.selection"),
            &[
                ("count", &tally.selected.to_string()),
                ("size", &byte_size(tally.bytes)),
            ],
        );
        div().child(cart_row_name(text, cx))
    }
}

fn set_groups(view: &WeakEntity<ExportDialog>, groups: Range<usize>, selected: bool, cx: &mut App) {
    update(view, cx, |dialog, _| {
        dialog.draft.set_groups(groups, selected)
    });
}

/// One category, pack or world row of the first step.
struct GroupRow {
    groups: Range<usize>,
    label: String,
    nested: bool,
    /// The row's position in the whole list, for its stable ID and fill.
    index: usize,
}

/// The pack or world folder name a nested row shows.
fn entry_name(snapshot: &ModpackExportSnapshot, group: usize) -> String {
    let entry = snapshot
        .groups
        .get(group)
        .and_then(|group| group.entry.as_deref())
        .unwrap_or_default();
    entry
        .split_once('/')
        .map_or(entry, |(_, name)| name)
        .to_owned()
}

/// Consecutive groups of one category, in snapshot order.
fn category_ranges(snapshot: &ModpackExportSnapshot) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (index, group) in snapshot.groups.iter().enumerate() {
        let continues = ranges.last().is_some_and(|range| {
            snapshot
                .groups
                .get(range.start)
                .is_some_and(|first| first.category == group.category)
        });
        match ranges.last_mut() {
            Some(range) if continues => range.end = index + 1,
            _ => ranges.push(index..index + 1),
        }
    }
    ranges
}

fn empty_note(snapshot: &ModpackExportSnapshot, cx: &Context<'_, ExportDialog>) -> Option<Div> {
    snapshot.files.is_empty().then(|| {
        cart_note(
            tr(cx, "instance-export.no-files"),
            NoteTone::Muted,
            None,
            cx,
        )
    })
}

fn protected_note(snapshot: &ModpackExportSnapshot, cx: &Context<'_, ExportDialog>) -> Option<Div> {
    (snapshot.protected > 0).then(|| {
        let text = interpolate(
            tr(cx, "instance-export.protected"),
            &[("count", &snapshot.protected.to_string())],
        );
        cart_note(text, NoteTone::Muted, None, cx)
    })
}

pub(super) fn category_key(category: ExportCategory) -> &'static str {
    match category {
        ExportCategory::GameSettings => "instance-export.category-game-settings",
        ExportCategory::PersonalRecords => "instance-export.category-personal-records",
        ExportCategory::OptiFine => "instance-export.category-optifine",
        ExportCategory::OldResources => "instance-export.category-old-resources",
        ExportCategory::MapRecords => "instance-export.category-map-records",
        ExportCategory::JeiRecords => "instance-export.category-jei-records",
        ExportCategory::EmiRecords => "instance-export.category-emi-records",
        ExportCategory::PatchouliRecords => "instance-export.category-patchouli-records",
        ExportCategory::Mods => "instance-export.category-mods",
        ExportCategory::ModConfig => "instance-export.category-mod-config",
        ExportCategory::DefaultConfig => "instance-export.category-default-config",
        ExportCategory::ImportantData => "instance-export.category-important-data",
        ExportCategory::ResourcePacks => "instance-export.category-resource-packs",
        ExportCategory::ShaderPacks => "instance-export.category-shader-packs",
        ExportCategory::Worlds => "instance-export.category-worlds",
        ExportCategory::Screenshots => "instance-export.category-screenshots",
        ExportCategory::Schematics => "instance-export.category-schematics",
        ExportCategory::Recordings => "instance-export.category-recordings",
        ExportCategory::Servers => "instance-export.category-servers",
        ExportCategory::Other => "instance-export.category-other",
    }
}
