// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Seed history, custom markers and visited structures persist per seed.

use super::Lab;
use axlauncher_core::desktop::{
    seed_history::{self as history, Completed, SavedMarker, SeedEntry, SeedHistory},
    seed_map::{Marker, versions},
};
use axlauncher_ui::{App, AppContext, Context, Window};

/// Colours offered for custom markers, matching the old seed map's swatches.
pub(super) const MARKER_COLORS: [u32; 6] =
    [0x22C55E, 0x3B82F6, 0xEAB308, 0xEF4444, 0xA855F7, 0xF97316];

use axlauncher_ui::{ClipboardItem, NotificationType, WindowExt, quiet_toast};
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

    pub(super) fn seed_text(&self, cx: &App) -> String {
        self.seed.read(cx).value().trim().to_owned()
    }

    pub(super) fn current_entry(&self, cx: &App) -> Option<&SeedEntry> {
        let seed = self.seed_text(cx);
        self.history.entries.iter().find(|entry| entry.seed == seed)
    }

    pub(super) fn load_history(&mut self, cx: &mut Context<'_, Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let revision = self.history_revision;
        let job = cx.background_spawn(async move { history::load(&root) });
        cx.spawn(async move |view, cx| {
            let loaded = job.await;
            let update = view.update(cx, |lab, cx| lab.history_saved(revision, loaded, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    /// Applies an edit locally at once and publishes it through the State owner.
    pub(super) fn edit_history(
        &mut self,
        edit: impl Fn(&mut SeedHistory) + Send + Clone + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        edit(&mut self.history);
        self.history_revision += 1;
        cx.notify();
        let Some(root) = self.root.clone() else {
            return;
        };
        let revision = self.history_revision;
        let job = cx.background_spawn(async move { history::update(&root, edit) });
        cx.spawn(async move |view, cx| {
            let saved = job.await;
            let update = view.update(cx, |lab, cx| lab.history_saved(revision, saved, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    /// A reply older than the latest local edit would roll that edit back, so it only reports errors.
    fn history_saved(
        &mut self,
        revision: u64,
        result: Result<SeedHistory, history::SeedHistoryError>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(saved) if revision == self.history_revision => self.history = saved,
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, "Could not save the seed map history");
                self.notice = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// Records the generated seed at the front of the history.
    pub(super) fn record_seed(&mut self, cx: &mut Context<'_, Self>) {
        let Some(&version) = self.version.read(cx).selected_value() else {
            return;
        };
        let seed = self.seed_text(cx);
        let source = self.seed_source.take().unwrap_or_default();
        let label = self.seed_label.take();
        let version = version.to_owned();
        self.edit_history(
            move |history| {
                let mut entry = SeedEntry::new(seed.clone(), version.clone(), source);
                entry.label.clone_from(&label);
                history.visit(entry);
            },
            cx,
        );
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

    pub(super) fn is_completed(&self, marker: Marker, cx: &App) -> bool {
        let key = completed_key(marker);
        self.current_entry(cx)
            .is_some_and(|entry| entry.completed.contains(&key))
    }

    pub(super) fn completed_set(&self, cx: &App) -> Vec<Completed> {
        self.current_entry(cx)
            .map(|entry| entry.completed.clone())
            .unwrap_or_default()
    }

    pub(super) fn toggle_completed(&mut self, marker: Marker, cx: &mut Context<'_, Self>) {
        let seed = self.seed_text(cx);
        let key = completed_key(marker);
        self.edit_history(move |history| toggle_done(history, &seed, key), cx);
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
        let seed = self.seed_text(cx);
        self.marker_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.drafting = false;
        self.edit_history(
            move |history| {
                let entry = history.entry_mut(&seed);
                entry
                    .into_iter()
                    .for_each(|e| e.markers.push(marker.clone()));
            },
            cx,
        );
    }

    pub(super) fn remove_marker(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let seed = self.seed_text(cx);
        self.edit_history(move |history| drop_marker(history, &seed, index), cx);
    }

    /// Custom markers of the current seed in the visible dimension, with their list index.
    pub(super) fn custom_markers(&self, cx: &App) -> Vec<(usize, SavedMarker)> {
        let dimension = self.dimension as i8;
        self.current_entry(cx)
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

fn toggle_done(history: &mut SeedHistory, seed: &str, key: Completed) {
    let Some(entry) = history.entry_mut(seed) else {
        return;
    };
    match entry.completed.iter().position(|done| *done == key) {
        Some(index) => drop(entry.completed.remove(index)),
        None => entry.completed.push(key),
    }
}

fn drop_marker(history: &mut SeedHistory, seed: &str, index: usize) {
    let markers = history.entry_mut(seed).map(|entry| &mut entry.markers);
    if let Some(markers) = markers.filter(|m| index < m.len()) {
        markers.remove(index);
    }
}

pub(super) fn completed_key(marker: Marker) -> Completed {
    Completed {
        feature: marker.kind as u32,
        x: marker.at[0],
        z: marker.at[1],
    }
}
