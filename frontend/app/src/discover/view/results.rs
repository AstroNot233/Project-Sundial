// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A catalog search result: the project art, its name and source, summary,
//! category tags and catalog statistics, with the install list action.

use axlauncher_content_render::ContentImages;
use axlauncher_core::desktop::content_catalog::{ProjectSummary, Provider};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, DesignIcon, ElementId, IntoElement, ListRowKind, TagKind, Window, h_flex,
    list_description, list_meta, list_meta_line, list_primary, list_row, list_stat, list_stat_line,
    list_title, tag,
};

use super::super::project_icon::project_icon;
use super::super::{
    Discover,
    project_labels::{category_labels, compact_count, primary_name, updated_ago},
    provider_label,
};
use crate::i18n::tr;

impl Discover {
    pub(super) fn render_search_result(
        &self,
        index: usize,
        project: &ProjectSummary,
        images: &ContentImages,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Resource;
        let source_tags = std::iter::once(project.source)
            .chain(project.counterpart.as_ref().map(|(source, _)| *source))
            .map(|source| Self::source_tag(source, cx));
        let title =
            list_title(kind, primary_name(project, cx).to_owned(), false, cx).children(source_tags);
        let action = self
            .project_modpack_button(project, cx)
            .map(IntoElement::into_any_element)
            .or_else(|| self.cart_button(project, cx))
            .unwrap_or_else(|| {
                self.project_button(
                    "catalog-search-project",
                    project.source,
                    &project.id,
                    &project.id,
                    cx,
                )
                .into_any_element()
            });
        let heading = h_flex()
            .w_full()
            .min_w_0()
            .justify_between()
            .gap_3()
            .child(title)
            .child(action);
        let key = project.id.clone();
        let source = project.source;
        list_row(
            ElementId::Name(format!("catalog-project-row:{}:{key}", provider_label(source)).into()),
            kind,
            index,
            false,
            cx,
        )
        .cursor_pointer()
        .on_click(
            cx.listener(move |view, _, window, cx| view.project(source, key.clone(), window, cx)),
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
                .child(Self::facts_line(index, project, cx)),
        )
    }

    pub(super) fn source_tag(provider: Provider, cx: &App) -> impl IntoElement + use<> {
        let label = provider_label(provider);
        tag(
            (ElementId::from("catalog-project-source"), label),
            TagKind::Source,
            label,
            cx,
        )
    }

    /// The category tags on the left and the download and update statistics on the right.
    fn facts_line(index: usize, project: &ProjectSummary, cx: &App) -> impl IntoElement + use<> {
        let tones = std::iter::once(TagKind::Primary).chain(std::iter::repeat(TagKind::Neutral));
        let tags = category_labels(&project.categories, cx)
            .into_iter()
            .zip(tones)
            .enumerate()
            .map(|(position, (label, tone))| {
                tag(
                    ("catalog-project-category", index * 8 + position),
                    tone,
                    label,
                    cx,
                )
            });
        let downloads = project.downloads.map(|count| {
            list_stat(
                DesignIcon::Download,
                compact_count(count),
                tr(cx, "discover.downloads"),
                cx,
            )
        });
        let updated = project
            .updated
            .as_deref()
            .and_then(|updated| updated_ago(updated, cx))
            .map(|age| list_meta(Some(DesignIcon::Clock.into()), age, cx));
        h_flex()
            .w_full()
            .justify_between()
            .gap_3()
            .child(list_meta_line().children(tags))
            .child(list_stat_line().children(downloads).children(updated))
    }
}
