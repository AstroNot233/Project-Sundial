// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The second step: browse the instance and adjust single files.

use axlauncher_core::desktop::modpacks::{ExportCandidate, ExportSources, ModpackExportSnapshot};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, CheckboxState, Context, Div, Icon, IconName, ListRowKind,
    NoteTone, TagKind, WeakEntity, Window, breadcrumb, breadcrumb_item, cart_note, cart_row,
    cart_row_name, cart_row_text, compact_secondary_button, div, h_flex, list_icon_button,
    quiet_checkbox, quiet_row_checkbox, search_input, tag, v_flex,
};

use super::selection::{FolderEntry, files_below, folder_entries, join, search};
use super::{ExportDialog, update};
use crate::byte_size::byte_size;
use crate::i18n::{interpolate, tr};
use crate::modpacks::options_list::check_state;

/// Keeps one listing cheap to draw; a search narrows larger folders.
const MAX_ROWS: usize = 300;

impl ExportDialog {
    pub(super) fn files_step(
        &mut self,
        snapshot: &ModpackExportSnapshot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let query = self.search.read(cx).value().trim().to_owned();
        let rows = self.listing(snapshot, &query, window, cx);
        v_flex()
            .gap_3()
            .child(cart_note(
                tr(cx, "instance-export.files-hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
            .child(self.files_toolbar(window, cx))
            .child(self.selection_summary(snapshot, cx))
            .when(query.is_empty(), |body| body.child(self.folder_path(cx)))
            .child(v_flex().children(rows))
            .into_any_element()
    }

    fn files_toolbar(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let view = cx.entity().downgrade();
        let selected_only = quiet_checkbox(
            "instance-export-selected-only",
            tr(cx, "instance-export.selected-only"),
            check_state(self.selected_only),
            false,
            window,
            cx,
        )
        .on_change(move |state, _, _, cx| {
            set_selected_only(&view, state == CheckboxState::Checked, cx);
        });
        let restore = compact_secondary_button(
            "instance-export-restore",
            !self.draft.has_manual_changes(),
            cx,
        )
        .label(tr(cx, "instance-export.restore"))
        .on_click(cx.listener(|dialog, _, _, cx| {
            dialog.draft.restore();
            super::changed(cx);
        }));
        h_flex()
            .gap_3()
            .items_center()
            .child(
                div().flex_1().min_w_0().child(
                    search_input(&self.search, true, false, cx)
                        .aria_label(tr(cx, "instance-export.search")),
                ),
            )
            .child(selected_only)
            .child(restore)
    }

    fn folder_path(&self, cx: &mut Context<'_, Self>) -> Div {
        let mut items: Vec<Button> = vec![self.folder_item(
            0,
            tr(cx, "instance-export.root").to_owned(),
            String::new(),
            cx,
        )];
        let mut path = String::new();
        for (index, segment) in self
            .folder
            .split('/')
            .filter(|segment| !segment.is_empty())
            .enumerate()
        {
            path = join(&path, segment);
            items.push(self.folder_item(index + 1, segment.to_owned(), path.clone(), cx));
        }
        breadcrumb(items, cx)
    }

    fn folder_item(
        &self,
        index: usize,
        label: String,
        path: String,
        cx: &mut Context<'_, Self>,
    ) -> Button {
        let current = path == self.folder;
        breadcrumb_item(("instance-export-path", index), label, current, cx)
            .on_click(cx.listener(move |dialog, _, _, cx| dialog.open_folder(path.clone(), cx)))
    }

    pub(super) fn open_folder(&mut self, folder: String, cx: &mut Context<'_, Self>) {
        self.folder = folder;
        super::changed(cx);
    }

    fn listing(
        &self,
        snapshot: &ModpackExportSnapshot,
        query: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let entries: Vec<FolderEntry<'_>> = if query.is_empty() {
            folder_entries(&snapshot.files, &self.folder)
        } else {
            search(&snapshot.files, query)
                .map(FolderEntry::File)
                .collect()
        };
        let visible: Vec<FolderEntry<'_>> = entries
            .into_iter()
            .filter(|entry| !self.selected_only || self.has_selection(snapshot, entry))
            .collect();
        let total = visible.len();
        let mut rows: Vec<AnyElement> = visible
            .into_iter()
            .take(MAX_ROWS)
            .enumerate()
            .map(|(index, entry)| match entry {
                FolderEntry::Folder { name, path } => {
                    self.folder_row(snapshot, name, path, index, window, cx)
                }
                FolderEntry::File(file) => {
                    self.file_row(file, !query.is_empty(), index, window, cx)
                }
            })
            .collect();
        if total > MAX_ROWS {
            let note = interpolate(
                tr(cx, "instance-export.truncated"),
                &[
                    ("shown", &MAX_ROWS.to_string()),
                    ("total", &total.to_string()),
                ],
            );
            rows.push(cart_note(note, NoteTone::Muted, None, cx).into_any_element());
        }
        if rows.is_empty() {
            rows.push(
                cart_note(
                    tr(cx, "instance-export.empty-folder"),
                    NoteTone::Muted,
                    None,
                    cx,
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn has_selection(&self, snapshot: &ModpackExportSnapshot, entry: &FolderEntry<'_>) -> bool {
        match entry {
            FolderEntry::Folder { path, .. } => {
                files_below(&snapshot.files, path).any(|file| self.draft.contains(file))
            }
            FolderEntry::File(file) => self.draft.contains(file),
        }
    }

    fn folder_row(
        &self,
        snapshot: &ModpackExportSnapshot,
        name: &str,
        path: String,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let tally = self.draft.tally(files_below(&snapshot.files, &path));
        let detail = interpolate(
            tr(cx, "instance-export.count"),
            &[
                ("selected", &tally.selected.to_string()),
                ("total", &tally.total.to_string()),
                ("size", &byte_size(tally.total_bytes)),
            ],
        );
        let view = cx.entity().downgrade();
        let folder = path.clone();
        let check = quiet_row_checkbox(
            ("instance-export-folder", index),
            name.to_owned(),
            tally.state(),
            false,
            window,
            cx,
        )
        .on_change(move |state, _, _, cx| {
            set_folder(&view, &folder, state == CheckboxState::Checked, cx);
        });
        let label = interpolate(tr(cx, "instance-export.open-folder"), &[("name", name)]);
        let open = list_icon_button(
            ("instance-export-open", index),
            ListRowKind::Content,
            IconName::ChevronRight,
            label,
            cx,
        )
        .on_click(cx.listener(move |dialog, _, _, cx| dialog.open_folder(path.clone(), cx)));
        cart_row(("instance-export-folder-row", index), index, cx)
            .items_center()
            .child(check)
            .child(Icon::new(IconName::Folder).text_color(cx.theme().muted_foreground))
            .child(cart_row_text(
                cart_row_name(name.to_owned(), cx),
                detail,
                cx,
            ))
            .child(open)
            .into_any_element()
    }

    fn set_folder(&mut self, folder: &str, selected: bool) {
        let super::Load::Ready(snapshot) = &self.load else {
            return;
        };
        let snapshot = snapshot.clone();
        self.draft
            .set_files(files_below(&snapshot.files, folder), selected);
    }

    fn file_row(
        &self,
        file: &ExportCandidate,
        full_path: bool,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let name = file
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&file.path)
            .to_owned();
        let detail = if full_path {
            format!("{} · {}", file.path, byte_size(file.size))
        } else {
            byte_size(file.size)
        };
        let view = cx.entity().downgrade();
        let path = file.path.clone();
        let check = quiet_row_checkbox(
            ("instance-export-file", index),
            name.clone(),
            check_state(self.draft.contains(file)),
            false,
            window,
            cx,
        )
        .on_change(move |state, _, _, cx| {
            set_file(&view, &path, state == CheckboxState::Checked, cx);
        });
        let title = source_tags(cart_row_name(name, cx), file.sources, index, cx);
        cart_row(("instance-export-file-row", index), index, cx)
            .items_center()
            .child(check)
            .child(Icon::new(IconName::File).text_color(cx.theme().muted_foreground))
            .child(cart_row_text(title, detail, cx))
            .into_any_element()
    }

    pub(super) fn set_file(&mut self, path: &str, selected: bool) {
        let super::Load::Ready(snapshot) = &self.load else {
            return;
        };
        let snapshot = snapshot.clone();
        let file = snapshot.files.iter().filter(|file| file.path == path);
        self.draft.set_files(file, selected);
    }
}

fn set_selected_only(view: &WeakEntity<ExportDialog>, selected_only: bool, cx: &mut App) {
    update(view, cx, |dialog, _| dialog.selected_only = selected_only);
}

fn set_folder(view: &WeakEntity<ExportDialog>, folder: &str, selected: bool, cx: &mut App) {
    update(view, cx, |dialog, _| dialog.set_folder(folder, selected));
}

fn set_file(view: &WeakEntity<ExportDialog>, path: &str, selected: bool, cx: &mut App) {
    update(view, cx, |dialog, _| dialog.set_file(path, selected));
}

/// Marks a file the content index already identifies on a catalog.
fn source_tags(name: Div, sources: ExportSources, index: usize, cx: &App) -> Div {
    let tags = [
        (sources.modrinth, "Modrinth", 0),
        (sources.curseforge, "CurseForge", 1),
    ];
    tags.into_iter()
        .filter(|(known, _, _)| *known)
        .fold(name, |name, (_, label, slot)| {
            name.child(tag(
                ("instance-export-source", index * 2 + slot),
                TagKind::Source,
                label,
                cx,
            ))
        })
}
