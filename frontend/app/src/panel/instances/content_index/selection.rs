// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::content::{
    ContentEntry, ContentSelection, ResourceKind, UpdateState,
};
use axlauncher_ui::Context;

use super::ContentIndexDebug;

#[derive(Default, Clone)]
pub(super) struct Selection(BTreeSet<String>);

impl Selection {
    pub(super) fn contains(&self, path: &str) -> bool {
        self.0.contains(path)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn prune(&mut self, entries: &[ContentEntry]) {
        let paths: BTreeSet<_> = entries
            .iter()
            .map(|entry| entry.relative_path.as_str())
            .collect();
        self.0.retain(|path| paths.contains(path.as_str()));
    }

    pub(super) fn items<'a>(
        &'a self,
        entries: &'a [ContentEntry],
    ) -> impl Iterator<Item = &'a ContentEntry> {
        entries
            .iter()
            .filter(|entry| self.contains(&entry.relative_path))
    }
}

impl ContentIndexDebug {
    pub(super) fn selectable_entries(&self) -> impl Iterator<Item = &ContentEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.kind() == ResourceKind::Mod)
    }

    pub(super) fn select_all(&mut self, selected: bool, cx: &mut Context<'_, Self>) {
        self.selected.0 = if selected {
            self.selectable_entries()
                .map(|entry| entry.relative_path.clone())
                .collect()
        } else {
            BTreeSet::new()
        };
        cx.notify();
    }

    pub(super) fn select_row(&mut self, path: &str, selected: bool, cx: &mut Context<'_, Self>) {
        if !selected {
            self.selected.0.remove(path);
        } else if self
            .selectable_entries()
            .any(|entry| entry.relative_path == path)
        {
            self.selected.0.insert(path.to_owned());
        }
        cx.notify();
    }

    pub(super) fn upgrades(&self, selected: bool) -> Vec<ContentSelection> {
        self.eligible_upgrades(selected)
            .map(ContentSelection::from)
            .collect()
    }

    pub(super) fn has_upgrades(&self, selected: bool) -> bool {
        self.eligible_upgrades(selected).next().is_some()
    }

    fn eligible_upgrades(&self, selected: bool) -> impl Iterator<Item = &ContentEntry> {
        self.selectable_entries().filter(move |entry| {
            (!selected || self.selected.contains(&entry.relative_path))
                && matches!(
                    entry.catalog_details().update,
                    UpdateState::Available { .. }
                )
        })
    }
}
