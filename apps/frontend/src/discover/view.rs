// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use crate::i18n::interpolate;
use axlauncher_content_render::ContentImages;
use axlauncher_core::desktop::content_catalog::VersionFile;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Context, Disableable, ElementId, Input,
    IntoElement, Label, RadioGroup, Render, Sizable, Window, div, h_flex, v_flex,
};

use super::kind_picker::kind_names;
use super::project_icon::project_icon;
use super::{
    Discover, MODES, Mode, Output, PROVIDERS, PageCursor, ProjectOutput, ProjectSummary,
    ProjectTab, Provider, VersionSummary, sort_options, tr,
};

impl Render for Discover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .id("discover")
            .flex_shrink_0()
            .gap_4()
            .children(self.cart_summary(cx))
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
    fn render_controls(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let providers = RadioGroup::horizontal("catalog-provider")
            .children(["Modrinth", "CurseForge"])
            .selected_index(
                PROVIDERS
                    .iter()
                    .position(|provider| *provider == self.provider),
            )
            .on_change(cx.listener(Self::select_provider));
        let modes = RadioGroup::horizontal("catalog-mode")
            .children(MODES.map(|mode| tr(cx, mode.label())))
            .selected_index(MODES.iter().position(|mode| *mode == self.mode))
            .on_change(cx.listener(Self::select_mode));
        let input_label = tr(cx, self.input_label());
        let loading = self.request.is_some();
        v_flex()
            .gap_2()
            .child(providers)
            .child(modes)
            .when(
                self.mode == Mode::Search && self.instance_search().is_none()
                    || (self.mode == Mode::Project && self.provider == Provider::CurseForge),
                |controls| controls.child(self.render_kind_picker(cx)),
            )
            .when(self.mode == Mode::Search, |controls| {
                controls.child(self.render_sort(cx))
            })
            .child(Label::new(input_label).text_sm())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(&self.input)
                                .id("catalog-query")
                                .small()
                                .aria_label(input_label),
                        ),
                    )
                    .child(
                        Button::new("catalog-run")
                            .small()
                            .primary()
                            .label(tr(cx, self.mode.action()))
                            .disabled(loading)
                            .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx))),
                    )
                    .when(loading, |row| {
                        row.child(
                            Button::new("catalog-cancel")
                                .small()
                                .ghost()
                                .label(tr(cx, "discover.cancel"))
                                .on_click(cx.listener(|view, _, _, cx| view.cancel(cx))),
                        )
                    }),
            )
    }

    fn render_sort(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        v_flex()
            .gap_1()
            .child(Label::new(tr(cx, "discover.sort.label")).text_sm())
            .child(
                RadioGroup::horizontal("catalog-sort")
                    .children(sort_options(self.provider).map(|(_, key)| tr(cx, key)))
                    .selected_index(
                        sort_options(self.provider).position(|(sort, _)| sort == self.sort),
                    )
                    .on_change(cx.listener(Self::select_sort)),
            )
    }

    fn input_label(&self) -> &'static str {
        match (self.mode, self.provider) {
            (Mode::Search, _) => "discover.search-terms",
            (Mode::Project, _) => "discover.project-key",
            (Mode::Match, Provider::Modrinth) => "discover.sha1",
            (Mode::Match, Provider::CurseForge) => "discover.fingerprint",
        }
    }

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
                .children(
                    page.items
                        .iter()
                        .map(|project| self.render_search_result(project, images, window, cx)),
                )
                .children(self.render_pagination(*paged, page.next, cx))
                .into_any_element(),
            Output::Project(project) => self.render_project(project, cx),
            Output::Matches(matches) => self.render_versions(matches, true, cx).into_any_element(),
        }
    }

    fn render_search_result(
        &self,
        project: &ProjectSummary,
        images: &ContentImages,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .id(ElementId::from((
                ElementId::from("catalog-project-row"),
                project.id.clone(),
            )))
            .items_start()
            .gap_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(project_icon(
                project.icon_url.as_deref(),
                images,
                window,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(project_heading(project, true, cx)),
            )
            .children(self.cart_button(project, cx))
            .child(self.project_button("catalog-search-project", &project.id, &project.id, cx))
    }

    fn render_project(&self, project: &ProjectOutput, cx: &Context<'_, Self>) -> AnyElement {
        let tabs = RadioGroup::horizontal("catalog-project-section")
            .children([tr(cx, "discover.description"), tr(cx, "discover.versions")])
            .selected_index(Some(usize::from(self.tab == ProjectTab::Versions)))
            .on_change(cx.listener(Self::select_tab));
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
            .child(project_heading(&project.project, false, cx))
            .children(self.cart_button(&project.project, cx))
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
                        .on_click(cx.listener(|view, _, window, cx| view.page(None, window, cx))),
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
            .on_click(cx.listener(move |view, _, window, cx| view.project(key.clone(), window, cx)))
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
                            .on_click(
                                cx.listener(|view, _, window, cx| view.page(None, window, cx)),
                            ),
                    )
                })
                .when_some(next, |row, cursor| {
                    row.child(Self::next_page_button(cursor, loading, cx))
                })
                .into_any_element(),
        )
    }

    fn next_page_button(cursor: PageCursor, loading: bool, cx: &Context<'_, Self>) -> Button {
        Button::new("catalog-next-page")
            .outline()
            .small()
            .label(tr(cx, "discover.next-page"))
            .disabled(loading)
            .on_click(cx.listener(move |view, _, window, cx| view.page(Some(cursor), window, cx)))
    }
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Search => "discover.search",
            Self::Project => "discover.project",
            Self::Match => "discover.match",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Search => "discover.search",
            Self::Project => "discover.view-project",
            Self::Match => "discover.match-action",
        }
    }
}

fn project_heading(
    project: &ProjectSummary,
    show_types: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let identity = project.slug.as_ref().map_or_else(
        || project.id.clone(),
        |slug| format!("{} · {slug}", project.id),
    );
    let kinds = show_types.then(|| kind_names(&project.kinds, cx)).flatten();
    let identity = kinds
        .map(|kinds| format!("{identity} · {kinds}"))
        .unwrap_or(identity);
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
#[path = "../../../../tests/apps/frontend/src/discover/view.rs"]
mod tests;
