// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_render::ContentImages;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Context, Disableable, ElementId,
    IntoElement, Label, ListRowKind, QuietTabs, Render, Sizable, Window, h_flex, list_description,
    list_meta, list_meta_line, list_primary, list_row, list_title, toolbar_surface, v_flex,
};

use super::kind_picker::kind_names;
use super::project_icon::project_icon;
use super::{Discover, Mode, Output, PageCursor, ProjectOutput, ProjectSummary, ProjectTab, tr};

#[path = "view/controls.rs"]
mod controls;
#[path = "view/project.rs"]
mod project;
#[path = "view/versions.rs"]
mod versions;
use project::{primary_name, project_heading};
#[cfg(test)]
use versions::file_id;

impl Render for Discover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .id("discover")
            .flex_shrink_0()
            .gap_4()
            .children(self.cart_summary(cx))
            .children(self.render_destinations(cx))
            .when(self.mode == Mode::Search, |view| {
                view.children(self.render_instance_filters(cx))
            })
            .child(self.render_controls(cx))
            .children(self.suggestion_list(cx))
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
    fn suggestion_list(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if self.suggestions.is_empty() {
            return None;
        }
        let buttons = self
            .suggestions
            .iter()
            .map(|suggestion| self.suggestion_button(&suggestion.name, &suggestion.project_id, cx));
        Some(v_flex().gap_1().children(buttons).into_any_element())
    }

    fn suggestion_button(&self, name: &str, id: &str, cx: &Context<'_, Self>) -> Button {
        let key = id.to_owned();
        Button::new(ElementId::Name(format!("discover-suggest-{id}").into()))
            .ghost()
            .small()
            .label(name.to_owned())
            .on_click(cx.listener(move |view, _, window, cx| {
                view.suggestions.clear();
                view.project(key.clone(), window, cx);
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
                remote_incomplete,
                images,
                paged,
                ..
            } => v_flex()
                .gap_2()
                .when(*remote_incomplete, |list| {
                    list.child(muted(tr(cx, "discover.search-incomplete"), cx))
                })
                .when(page.items.is_empty(), |list| {
                    list.child(muted(tr(cx, "discover.no-projects"), cx))
                })
                .child(v_flex().w_full().overflow_hidden().rounded_lg().children(
                    page.items.iter().enumerate().map(|(index, project)| {
                        self.render_search_result(index, project, images, window, cx)
                    }),
                ))
                .children(self.render_pagination(*paged, page.next.clone(), cx))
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
            .child(list_title(
                kind,
                primary_name(project, cx).to_owned(),
                false,
                cx,
            ))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .children(self.cart_button(project, cx))
                    .child(self.project_button(
                        "catalog-search-project",
                        &project.id,
                        &project.id,
                        cx,
                    )),
            );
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
