// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_core::desktop::content_catalog::{VersionFile, VersionSummary};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Button, Context, Disableable, ElementId, IntoElement, Label, Sizable,
    div, h_flex, v_flex,
};

use crate::i18n::interpolate;

use super::{Discover, muted, tr};

impl Discover {
    pub(super) fn render_versions(
        &self,
        versions: &[VersionSummary],
        matches: bool,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let empty_key = if matches {
            "discover.no-match"
        } else {
            "discover.no-versions"
        };
        v_flex()
            .gap_1()
            .when(versions.is_empty(), |list| {
                list.child(muted(tr(cx, empty_key), cx))
            })
            .children(
                versions
                    .iter()
                    .map(|version| self.version_row(version, matches, cx)),
            )
    }

    fn version_row(
        &self,
        version: &VersionSummary,
        matches: bool,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let separator = tr(cx, "discover.list-separator");
        let game_versions = version.game_versions.join(separator);
        let loaders = version.loaders.join(separator);
        let date = version
            .date
            .as_deref()
            .map(|date| date.split_once('T').map_or(date, |(date, _)| date));
        let identity = format!("{} · {}", version.project_id, version.id);
        h_flex()
            .id(ElementId::from((
                ElementId::from("catalog-version-row"),
                version.id.clone(),
            )))
            .items_start()
            .gap_3()
            .justify_between()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(Label::new(version.number.clone()).text_sm())
                    .child(muted(identity, cx))
                    .children(date.map(|value| muted(value.to_owned(), cx)))
                    .when(!game_versions.is_empty(), |row| {
                        row.child(muted(game_versions, cx))
                    })
                    .when(!loaders.is_empty(), |row| row.child(muted(loaders, cx)))
                    .children(self.version_files(&version.files, cx)),
            )
            .when(matches, |row| {
                row.child(self.project_button(
                    "catalog-match-project",
                    &version.id,
                    &version.project_id,
                    cx,
                ))
            })
    }

    fn version_files(&self, files: &[VersionFile], cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut occurrences = BTreeMap::new();
        files
            .iter()
            .map(|file| {
                let occurrence = occurrences.entry(file.name()).or_default();
                let id = file_id(file.name(), *occurrence);
                *occurrence += 1;
                self.version_file(file, id, cx)
            })
            .collect()
    }

    fn version_file(
        &self,
        file: &VersionFile,
        id: ElementId,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let name = file.name();
        let mut row = h_flex()
            .id(id)
            .gap_2()
            .justify_between()
            .child(div().min_w_0().flex_1().child(muted(name.to_owned(), cx)));
        if file.download_available() {
            let file = file.clone();
            row = row.child(
                Button::new("catalog-save-file")
                    .outline()
                    .small()
                    .flex_shrink_0()
                    .label(tr(cx, "discover.download-file"))
                    .accessibility_label(interpolate(
                        tr(cx, "discover.download-file-label"),
                        &[("name", name)],
                    ))
                    .disabled(self.paths.is_none() || self.download.is_busy())
                    .on_click(cx.listener(move |view, _, _, cx| view.save_file(file.clone(), cx))),
            );
        } else {
            row = row.child(muted(tr(cx, "discover.download-unavailable"), cx));
        }
        row.into_any_element()
    }
}

pub(super) fn file_id(name: &str, occurrence: usize) -> ElementId {
    ElementId::from((
        ElementId::named_usize("catalog-version-file", occurrence),
        name.to_owned(),
    ))
}
