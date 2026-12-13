// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Seed history, custom markers and visited structures persist per seed.

use super::Lab;
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_history::{self as history, Completed, SavedMarker, SeedEntry, SeedHistory},
    seed_map::{Marker, versions},
};
use axlauncher_ui::{
    AppContext, ClipboardItem, Context, NotificationType, Window, WindowExt, quiet_toast,
};
use std::collections::VecDeque;

/// Colours offered for custom markers, matching the old seed map's swatches.
pub(super) const MARKER_COLORS: [u32; 6] =
    [0x22C55E, 0x3B82F6, 0xEAB308, 0xEF4444, 0xA855F7, 0xF97316];

type HistoryEdit = Box<dyn FnOnce(&mut SeedHistory) + Send>;

struct HistoryWork {
    root: DataRoot,
    revision: u64,
    edit: Option<HistoryEdit>,
}

impl HistoryWork {
    fn run(self) -> Result<SeedHistory, history::SeedHistoryError> {
        match self.edit {
            Some(edit) => history::update(&self.root, edit),
            None => history::load(&self.root),
        }
    }
}

#[derive(Default)]
pub(super) struct HistoryQueue {
    pending: VecDeque<HistoryWork>,
    busy: bool,
    revision: u64,
}

impl HistoryQueue {
    fn take_next(&mut self) -> Option<HistoryWork> {
        if self.busy {
            return None;
        }
        let work = self.pending.pop_front()?;
        self.busy = true;
        Some(work)
    }

    fn push(&mut self, root: DataRoot, edit: Option<HistoryEdit>) {
        self.revision += 1;
        self.pending.push_back(HistoryWork {
            root,
            revision: self.revision,
            edit,
        });
    }

    fn complete(&mut self) {
        self.busy = false;
    }

    fn is_current(&self, revision: u64) -> bool {
        self.revision == revision
    }
}

impl Lab {
    /// Copies `/tp` to the block; without a known height the player keeps their own Y.
    pub(super) fn copy_teleport(
        &self,
        [x, z]: [i32; 2],
        y: Option<i32>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let y = y.map_or_else(|| "~".to_owned(), |y| y.to_string());
        cx.write_to_clipboard(ClipboardItem::new_string(format!("/tp @s {x} {y} {z}")));
        let message = crate::i18n::tr(cx, "seed-map.teleport-copied");
        window.push_notification(quiet_toast(NotificationType::Success, message, cx), cx);
    }

    pub(super) fn current_entry(&self) -> Option<&SeedEntry> {
        let seed = &self.generated_seed.as_ref()?.seed;
        self.history
            .entries
            .iter()
            .find(|entry| &entry.seed == seed)
    }

    pub(super) fn load_history(&mut self, cx: &mut Context<'_, Self>) {
        self.enqueue_history(None, cx);
    }

    /// Applies an edit locally at once and publishes it through the State owner.
    pub(super) fn edit_history(
        &mut self,
        edit: impl Fn(&mut SeedHistory) + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        edit(&mut self.history);
        self.enqueue_history(Some(Box::new(edit)), cx);
        cx.notify();
    }

    fn enqueue_history(&mut self, edit: Option<HistoryEdit>, cx: &mut Context<'_, Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.history_io.push(root, edit);
        self.pump_history(cx);
    }

    fn pump_history(&mut self, cx: &mut Context<'_, Self>) {
        let Some(work) = self.history_io.take_next() else {
            return;
        };
        let (root, revision) = (work.root.clone(), work.revision);
        let job = cx.background_spawn(async move { work.run() });
        cx.spawn(async move |view, cx| {
            let saved = job.await;
            let update = view.update(cx, |lab, cx| lab.history_saved(&root, revision, saved, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    /// A reply older than the latest local edit would roll that edit back, so it only reports errors.
    fn history_saved(
        &mut self,
        root: &DataRoot,
        revision: u64,
        result: Result<SeedHistory, history::SeedHistoryError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.history_io.complete();
        let same_root = self
            .root
            .as_ref()
            .is_some_and(|current| current.identity() == root.identity());
        match result {
            Ok(saved) if same_root && self.history_io.is_current(revision) => self.history = saved,
            Ok(_) => {}
            Err(error) if same_root => {
                tracing::warn!(%error, "Could not save the seed map history");
                self.notice = Some(error.to_string());
            }
            Err(error) => tracing::warn!(%error, "Could not save the seed map history"),
        }
        self.pump_history(cx);
        cx.notify();
    }

    /// Records the generated seed at the front of the history.
    pub(super) fn record_generated_seed(
        &mut self,
        world_changed: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(&version) = self.version.read(cx).selected_value() else {
            return;
        };
        let seed = self.seed.read(cx).value().trim().to_owned();
        if !world_changed
            && self
                .generated_seed
                .as_ref()
                .is_some_and(|entry| entry.seed == seed)
        {
            return;
        }
        let source = self.seed_source.take().unwrap_or_default();
        let mut entry = SeedEntry::new(seed, version.to_owned(), source);
        entry.label = self.seed_label.take();
        self.generated_seed = Some(entry.clone());
        self.edit_history(move |history| history.visit(entry.clone()), cx);
    }

    pub(super) fn edit_generated_seed(
        &mut self,
        edit: impl Fn(&mut SeedEntry) + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(entry) = self.generated_seed.clone() else {
            return;
        };
        self.edit_history(move |history| edit_seed(history, &entry, &edit), cx);
    }

    pub(super) fn apply_entry(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(entry) = self.history.entries.get(index).cloned() else {
            return;
        };
        self.seed_source = Some(entry.source);
        self.seed_label = entry.label;
        self.seed
            .update(cx, |field, cx| field.set_value(entry.seed, window, cx));
        self.select_version(&entry.version, window, cx);
        self.generate(cx);
    }

    pub(super) fn select_version(
        &mut self,
        version: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(known) = versions().into_iter().find(|known| *known == version) else {
            return;
        };
        self.version.update(cx, |picker, cx| {
            picker.set_selected_value(&known, window, cx)
        });
    }

    pub(super) fn remove_entry(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(seed) = self.history.entries.get(index).map(|e| e.seed.clone()) else {
            return;
        };
        self.edit_history(
            move |history| history.entries.retain(|e| e.seed != seed),
            cx,
        );
    }

    pub(super) fn clear_history(&mut self, cx: &mut Context<'_, Self>) {
        self.edit_history(|history| history.entries.clear(), cx);
    }

    pub(super) fn is_completed(&self, marker: Marker) -> bool {
        let key = completed_key(marker);
        self.current_entry()
            .is_some_and(|entry| entry.completed.contains(&key))
    }

    pub(super) fn completed_set(&self) -> Vec<Completed> {
        self.current_entry()
            .map(|entry| entry.completed.clone())
            .unwrap_or_default()
    }

    pub(super) fn toggle_completed(&mut self, marker: Marker, cx: &mut Context<'_, Self>) {
        let key = completed_key(marker);
        self.edit_generated_seed(move |entry| toggle_done(entry, key), cx);
    }

    pub(super) fn add_marker(
        &mut self,
        at: [i32; 2],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let typed = self.marker_name.read(cx).value().trim().to_owned();
        let name = if typed.is_empty() {
            format!("{}, {}", at[0], at[1])
        } else {
            typed
        };
        let marker = SavedMarker {
            name,
            color: self.marker_color,
            dimension: self.dimension as i8,
            x: at[0],
            z: at[1],
        };
        self.marker_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.drafting = false;
        self.edit_generated_seed(move |entry| entry.markers.push(marker.clone()), cx);
    }

    pub(super) fn remove_marker(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        let Some(marker) = entry.markers.get(index).cloned() else {
            return;
        };
        let seed = entry.seed.clone();
        self.edit_history(
            move |history| drop_marker(history, &seed, index, &marker),
            cx,
        );
    }

    /// Custom markers of the current seed in the visible dimension, with their list index.
    pub(super) fn custom_markers(&self) -> Vec<(usize, SavedMarker)> {
        let dimension = self.dimension as i8;
        self.current_entry()
            .map(|entry| {
                entry
                    .markers
                    .iter()
                    .enumerate()
                    .filter(|(_, marker)| marker.dimension == dimension)
                    .map(|(index, marker)| (index, marker.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn edit_seed(history: &mut SeedHistory, seed: &SeedEntry, edit: &impl Fn(&mut SeedEntry)) {
    if history.entry_mut(&seed.seed).is_none() {
        history.visit(seed.clone());
    }
    if let Some(entry) = history.entry_mut(&seed.seed) {
        edit(entry);
    }
}

fn toggle_done(entry: &mut SeedEntry, key: Completed) {
    match entry.completed.iter().position(|done| *done == key) {
        Some(index) => drop(entry.completed.remove(index)),
        None => entry.completed.push(key),
    }
}

fn drop_marker(history: &mut SeedHistory, seed: &str, index: usize, marker: &SavedMarker) {
    let Some(entry) = history.entry_mut(seed) else {
        return;
    };
    let index = if entry.markers.get(index) == Some(marker) {
        Some(index)
    } else {
        entry
            .markers
            .iter()
            .position(|candidate| candidate == marker)
    };
    if let Some(index) = index {
        entry.markers.remove(index);
    }
}

pub(super) fn completed_key(marker: Marker) -> Completed {
    Completed {
        feature: marker.kind as u32,
        x: marker.at[0],
        z: marker.at[1],
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/lab/src/lab/navigation/journal.rs"]
mod tests;
