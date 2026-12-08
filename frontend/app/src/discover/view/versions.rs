// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_core::desktop::content_catalog::{
    ProjectKind, ProjectSummary, ReleaseChannel, VersionFile, VersionSummary,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, DesignIcon, Disableable, ElementId, IntoElement, ListRowKind,
    Sizable, TagKind, add_button, div, h_flex, list_actions, list_meta, list_meta_line,
    list_primary, list_row, list_title, tag, v_flex,
};

use crate::i18n::interpolate;

use super::{
    Discover, Output,
    modpack_panel::{channel_label, games},
    muted, tr,
};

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
                    .enumerate()
                    .map(|(index, version)| self.version_row(index, version, matches, cx)),
            )
    }

    fn version_row(
        &self,
        index: usize,
        version: &VersionSummary,
        matches: bool,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let modpack = self.modpack_version_project(matches);
        let selected = modpack.is_some()
            && self.is_chosen_pack(&version.project_id)
            && self.is_pack_version_selected(&version.id);
        let kind = ListRowKind::Content;
        let title = h_flex()
            .gap_1p5()
            .child(list_title(kind, version.number.clone(), false, cx))
            .children(
                channel_label(
                    version
                        .channel
                        .filter(|channel| *channel != ReleaseChannel::Release),
                    cx,
                )
                .map(|label| {
                    tag(
                        ("catalog-version-channel", index),
                        TagKind::Snapshot,
                        label,
                        cx,
                    )
                }),
            );
        let meta = version_metadata(version, cx);
        let action = self.version_action(index, version, matches, modpack, selected, cx);
        list_row(
            ElementId::from((ElementId::from("catalog-version-row"), version.id.clone())),
            kind,
            index,
            selected,
            cx,
        )
        .when(modpack.is_none(), |row| row.h_auto().py_2())
        .child(
            list_primary(kind, title)
                .child(meta)
                .when(modpack.is_none(), |column| {
                    column.children(self.version_files(&version.files, cx))
                }),
        )
        .children(action.map(|action| list_actions(kind).child(action)))
    }

    fn version_action(
        &self,
        index: usize,
        version: &VersionSummary,
        matches: bool,
        modpack: Option<&ProjectSummary>,
        selected: bool,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        if let Some(project) = modpack {
            return Some(self.choose_version(index, project, version, selected, cx));
        }
        matches.then(|| {
            self.project_button(
                "catalog-match-project",
                &version.id,
                &version.project_id,
                cx,
            )
        })
    }

    fn modpack_version_project(&self, matches: bool) -> Option<&ProjectSummary> {
        if matches || self.instance_search().is_some() {
            return None;
        }
        let Some(Output::Project(project)) = &self.output else {
            return None;
        };
        project
            .project
            .kinds
            .contains(&ProjectKind::Modpack)
            .then_some(&project.project)
    }

    fn choose_version(
        &self,
        index: usize,
        project: &ProjectSummary,
        version: &VersionSummary,
        selected: bool,
        cx: &Context<'_, Self>,
    ) -> Button {
        let project = project.clone();
        let version = version.clone();
        let label = tr(
            cx,
            if selected {
                "discover.modpack.chosen-version"
            } else {
                "discover.modpack.choose-version"
            },
        );
        add_button(("catalog-version-choose", index), false, selected, cx)
            .label(label)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.choose_modpack(&project, Some(version.clone()), window, cx)
            }))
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

fn version_metadata(version: &VersionSummary, cx: &axlauncher_ui::App) -> axlauncher_ui::Div {
    let separator = tr(cx, "discover.list-separator");
    let game_versions = version.game_versions.join(separator);
    let loaders = version.loaders.join(separator);
    let date = version
        .date
        .as_deref()
        .map(|date| date.split_once('T').map_or(date, |(date, _)| date));
    list_meta_line()
        .children(date.map(|date| list_meta(Some(DesignIcon::Clock.into()), date.to_owned(), cx)))
        .when(!game_versions.is_empty(), |line| {
            line.child(list_meta(
                Some(DesignIcon::Box.into()),
                games(version, 3, cx),
                cx,
            ))
        })
        .when(!loaders.is_empty(), |line| {
            line.child(list_meta(Some(DesignIcon::Layers.into()), loaders, cx))
        })
}
