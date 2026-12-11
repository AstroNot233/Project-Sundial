// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Context, Disableable, ElementId,
    IntoElement, Label, QuietTabs, Render, ScrollableElement, Sizable, Window, div, h_flex,
    toolbar_surface, v_flex,
};

use axlauncher_content_render::ContentImages;
use axlauncher_core::desktop::content_catalog::{
    LocalSuggestion, Page, ProjectSummary, Provider, SourceStatus,
};

use crate::i18n::interpolate;

use super::{Discover, Output, PageCursor, ProjectOutput, ProjectTab, provider_label, tr};

#[path = "view/bbsmc_download.rs"]
mod bbsmc_download;
#[path = "view/modpacks.rs"]
mod modpacks;
#[path = "view/project.rs"]
mod project;
#[path = "view/project_sources.rs"]
mod project_sources;
#[path = "view/results.rs"]
mod results;
#[path = "view/versions.rs"]
mod versions;
use project::project_heading;
#[cfg(test)]
use versions::file_id;

impl Render for Discover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let cart = (!self.modpack_view(cx)).then(|| self.render_cart_panel(window, cx));
        h_flex()
            .id("discover")
            .size_full()
            .min_h_0()
            .items_start()
            .child(self.render_catalog(window, cx))
            .children(cart)
    }
}

impl Discover {
    /// The toolbar above the scrolling results column.
    fn render_catalog(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let notices = v_flex()
            .px_6()
            .gap_2()
            .when(self.has_notices(), |notices| notices.py_3())
            .children(self.suggestion_list(cx))
            .children(self.download.label(cx))
            .children(self.error.as_ref().map(|error| error_label(error, cx)))
            .when(self.request.is_some(), |view| {
                view.child(muted(tr(cx, "discover.loading"), cx))
            });
        v_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(self.render_controls(cx))
            .child(
                div()
                    .id("discover-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(notices)
                    .children(
                        self.output
                            .as_ref()
                            .map(|result| self.render_output(result, window, cx)),
                    ),
            )
    }

    fn has_notices(&self) -> bool {
        !self.suggestions.is_empty()
            || self.download.is_busy()
            || self.error.is_some()
            || self.request.is_some()
    }

    fn suggestion_list(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if self.suggestions.is_empty() {
            return None;
        }
        let buttons = self
            .suggestions
            .iter()
            .map(|suggestion| Self::suggestion_button(suggestion, cx));
        Some(v_flex().gap_1().children(buttons).into_any_element())
    }

    fn suggestion_button(suggestion: &LocalSuggestion, cx: &Context<'_, Self>) -> Button {
        let key = suggestion.project_id.clone();
        let provider = suggestion.provider;
        Button::new(ElementId::Name(
            format!("discover-suggest-{}-{key}", provider_label(provider)).into(),
        ))
        .ghost()
        .small()
        .label(suggestion.name.clone())
        .on_click(cx.listener(move |view, _, window, cx| {
            view.suggestions.clear();
            view.project(provider, key.clone(), window, cx);
        }))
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
                sources,
                images,
                paged,
                ..
            } => self.render_search_output(page, sources, images, *paged, window, cx),
            Output::Project(project) => div()
                .px_6()
                .py_4()
                .child(self.render_project(project, cx))
                .into_any_element(),
            Output::Matches { provider, versions } => div()
                .px_6()
                .py_4()
                .child(self.render_versions(versions, Some(*provider), cx))
                .into_any_element(),
        }
    }

    fn render_search_output(
        &self,
        page: &Page<ProjectSummary>,
        sources: &[(Provider, SourceStatus)],
        images: &ContentImages,
        paged: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let notices: Vec<_> = sources
            .iter()
            .filter_map(|(provider, status)| Self::source_notice(*provider, status, cx))
            .collect();
        let empty = (page.items.is_empty()
            && (sources.is_empty()
                || sources
                    .iter()
                    .any(|(_, status)| *status == SourceStatus::Ok)))
        .then(|| muted(tr(cx, "discover.no-projects"), cx));
        let notes = v_flex()
            .px_6()
            .gap_2()
            .when(!notices.is_empty() || page.items.is_empty(), |notes| {
                notes.py_3()
            })
            .children((!notices.is_empty()).then(|| self.retry_search(cx)))
            .children(notices)
            .children(empty);
        let mut rows = Vec::with_capacity(page.items.len());
        for (index, project) in page.items.iter().enumerate() {
            let row = self.render_search_result(index, project, images, window, cx);
            rows.push(row.into_any_element());
        }
        let pagination = self
            .render_pagination(paged, page.next.clone(), cx)
            .map(|pages| div().px_6().py_4().child(pages));
        v_flex()
            .w_full()
            .child(notes)
            .children(rows)
            .children(pagination)
            .into_any_element()
    }

    fn source_notice(provider: Provider, status: &SourceStatus, cx: &App) -> Option<Label> {
        let source = provider_label(provider);
        let (key, reason) = match status {
            SourceStatus::Ok => return None,
            SourceStatus::Failed(reason) => ("discover.source-failed", reason.as_str()),
            SourceStatus::Skipped(_) => ("discover.source-skipped-key", ""),
        };
        Some(
            muted(
                interpolate(tr(cx, key), &[("source", source), ("reason", reason)]),
                cx,
            )
            .id((ElementId::from("discover-source-notice"), source)),
        )
    }

    fn retry_search(&self, cx: &Context<'_, Self>) -> AnyElement {
        h_flex()
            .child(
                Button::new("catalog-retry-search")
                    .small()
                    .outline()
                    .label(tr(cx, "discover.retry"))
                    .disabled(self.request.is_some())
                    .on_click(cx.listener(|view, _, window, cx| view.page(None, window, cx))),
            )
            .into_any_element()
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
            .child(self.render_project_sources(project, cx))
            .children(
                self.project_modpack_action(&project.project, cx)
                    .or_else(|| self.cart_button(&project.project, cx)),
            )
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
                .child(self.render_versions(&page.items, None, cx))
                .children(self.render_pagination(project.paged, page.next.clone(), cx))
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

    fn project_button(
        &self,
        namespace: &'static str,
        provider: Provider,
        id: &str,
        project_id: &str,
        cx: &Context<'_, Self>,
    ) -> Button {
        let key = project_id.to_owned();
        Button::new(ElementId::Name(
            format!("{namespace}:{}:{id}", provider_label(provider)).into(),
        ))
        .outline()
        .small()
        .flex_shrink_0()
        .label(tr(cx, "discover.view-project"))
        .disabled(self.request.is_some())
        .on_click(
            cx.listener(move |view, _, window, cx| view.project(provider, key.clone(), window, cx)),
        )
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
            .on_click(
                cx.listener(move |view, _, window, cx| view.page(Some(cursor.clone()), window, cx)),
            )
    }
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
