// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

mod controls;

use std::collections::BTreeMap;

use crate::i18n::interpolate;
use axlauncher_content_render::ContentImages;
use axlauncher_core::desktop::content_catalog::VersionFile;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, Context, Disableable, ElementId, IntoElement, Label,
    ListRowKind, QuietTabs, Render, Sizable, Window, div, h_flex, list_description, list_meta,
    list_meta_line, list_primary, list_row, list_title, toolbar_surface, v_flex,
};

use super::kind_picker::kind_names;
use super::project_icon::project_icon;
use super::{
    Discover, Output, PageCursor, ProjectOutput, ProjectSummary, ProjectTab, VersionSummary, tr,
};

impl Render for Discover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .id("discover")
            .flex_shrink_0()
            .gap_4()
            .child(self.render_controls(cx))
            .children(self.download.label(cx))
            .children(self.error.as_ref().map(|error| error_label(error, cx)))
            .when(self.request.is_some(), |view| {
                view.child(muted(tr(cx, "discover.loading"), cx))
            })
            .children(
                self.output
                    .as_ref()
                    .map(|result| self.render_output(result, window, cx)),
            )
    }
}

impl Discover {
    fn render_output(
        &self,
        result: &Output,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        match result {
            Output::Search {
                page,
                images,
                paged,
                ..
            } => v_flex()
                .gap_2()
                .when(page.items.is_empty(), |list| {
                    list.child(muted(tr(cx, "discover.no-projects"), cx))
                })
                .child(v_flex().w_full().overflow_hidden().rounded_lg().children(
                    page.items.iter().enumerate().map(|(index, project)| {
                        self.render_search_result(index, project, images, window, cx)
                    }),
                ))
                .children(self.render_pagination(*paged, page.next, cx))
                .into_any_element(),
            Output::Project(project) => self.render_project(project, cx),
            Output::Matches(matches) => self.render_versions(matches, true, cx).into_any_element(),
        }
    }

    fn render_search_result(
        &self,
        index: usize,
        project: &ProjectSummary,
        images: &ContentImages,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Resource;
        let heading = h_flex()
            .w_full()
            .min_w_0()
            .justify_between()
            .gap_3()
            .child(list_title(kind, project.name.clone(), false, cx))
            .child(self.project_button("catalog-search-project", &project.id, &project.id, cx));
        let identity = project.slug.as_ref().map_or_else(
            || project.id.clone(),
            |slug| format!("{} · {slug}", project.id),
        );
        let kinds = kind_names(&project.kinds, cx);
        list_row(
            ElementId::from((ElementId::from("catalog-project-row"), project.id.clone())),
            kind,
            index,
            false,
            cx,
        )
        .child(project_icon(
            project.icon_url.as_deref(),
            images,
            window,
            cx,
        ))
        .child(
            list_primary(kind, heading)
                .when(!project.summary.is_empty(), |primary| {
                    primary.child(list_description(project.summary.clone(), cx))
                })
                .child(
                    list_meta_line()
                        .child(list_meta(None, identity, cx))
                        .children(kinds.map(|kinds| list_meta(None, kinds, cx))),
                ),
        )
    }

    fn render_project(&self, project: &ProjectOutput, cx: &Context<'_, Self>) -> AnyElement {
        let tabs = ["discover.description", "discover.versions"]
            .into_iter()
            .fold(QuietTabs::folder("catalog-project-section"), |tabs, key| {
                tabs.tab(None, tr(cx, key))
            })
            .selected_index(usize::from(self.tab == ProjectTab::Versions))
            .on_change(cx.listener(Self::select_tab));
        // The selected folder tab takes the page color, so the row sits on a raised band.
        let tabs = toolbar_surface(cx)
            .rounded_t_lg()
            .pt_2()
            .pb_0()
            .px_3()
            .child(tabs);
        let body = match self.tab {
            ProjectTab::Description => match &project.description {
                Ok(Some(document)) => document.view().scrollable(false).into_any_element(),
                Ok(None) => muted(tr(cx, "discover.no-description"), cx).into_any_element(),
                Err(error) => error_label(error, cx).into_any_element(),
            },
            ProjectTab::Versions => self.render_project_versions(project, cx),
        };
        v_flex()
            .gap_3()
            .child(project_heading(&project.project, cx))
            .child(tabs)
            .child(body)
            .into_any_element()
    }

    fn render_project_versions(
        &self,
        project: &ProjectOutput,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        match &project.versions {
            Ok(page) => v_flex()
                .gap_2()
                .child(self.render_versions(&page.items, false, cx))
                .children(self.render_pagination(project.paged, page.next, cx))
                .into_any_element(),
            Err(error) => v_flex()
                .gap_2()
                .items_start()
                .child(error_label(error, cx))
                .child(
                    Button::new("catalog-retry-versions")
                        .small()
                        .outline()
                        .label(tr(cx, "discover.retry-versions"))
                        .disabled(self.request.is_some())
                        .on_click(cx.listener(|view, _, _, cx| view.page(None, cx))),
                )
                .into_any_element(),
        }
    }

    fn render_versions(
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

    fn project_button(
        &self,
        namespace: &'static str,
        id: &str,
        project_id: &str,
        cx: &Context<'_, Self>,
    ) -> Button {
        let key = project_id.to_owned();
        Button::new(ElementId::Name(format!("{namespace}:{id}").into()))
            .outline()
            .small()
            .flex_shrink_0()
            .label(tr(cx, "discover.view-project"))
            .disabled(self.request.is_some())
            .on_click(cx.listener(move |view, _, _, cx| view.project(key.clone(), cx)))
    }

    fn render_pagination(
        &self,
        paged: bool,
        next: Option<PageCursor>,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        if !paged && next.is_none() {
            return None;
        }
        let loading = self.request.is_some();
        Some(
            h_flex()
                .gap_2()
                .when(paged, |row| {
                    row.child(
                        Button::new("catalog-first-page")
                            .outline()
                            .small()
                            .label(tr(cx, "discover.first-page"))
                            .disabled(loading)
                            .on_click(cx.listener(|view, _, _, cx| view.page(None, cx))),
                    )
                })
                .when_some(next, |row, cursor| {
                    row.child(
                        Button::new("catalog-next-page")
                            .outline()
                            .small()
                            .label(tr(cx, "discover.next-page"))
                            .disabled(loading)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.page(Some(cursor), cx)),
                            ),
                    )
                })
                .into_any_element(),
        )
    }
}

fn project_heading(project: &ProjectSummary, cx: &App) -> impl IntoElement + use<> {
    let identity = project.slug.as_ref().map_or_else(
        || project.id.clone(),
        |slug| format!("{} · {slug}", project.id),
    );
    v_flex()
        .min_w_0()
        .gap_1()
        .child(Label::new(project.name.clone()).text_sm())
        .child(muted(identity, cx))
        .when(!project.summary.is_empty(), |header| {
            header.child(muted(project.summary.clone(), cx))
        })
}

fn file_id(name: &str, occurrence: usize) -> ElementId {
    ElementId::from((
        ElementId::named_usize("catalog-version-file", occurrence),
        name.to_owned(),
    ))
}

// Labels derive their default accessibility ID from the caller's location.
#[track_caller]
fn muted(text: impl Into<axlauncher_ui::SharedString>, cx: &App) -> Label {
    Label::new(text)
        .text_sm()
        .text_color(cx.theme().muted_foreground)
}

#[track_caller]
fn error_label(error: &str, cx: &App) -> Label {
    Label::new(error.to_owned())
        .text_sm()
        .text_color(cx.theme().danger)
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/discover/view.rs"]
mod tests;
