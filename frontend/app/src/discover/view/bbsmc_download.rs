// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content_catalog::{DownloadSite, ExternalDownload, VersionSummary};
use axlauncher_ui::kit::base::Link;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, Context, ElementId, Entity, IntoElement, Label, ScrollableElement,
    Window, compact_secondary_button, open_quiet_dialog, v_flex,
};

use super::{Discover, muted};
use crate::{
    i18n::{interpolate, tr},
    modpacks::catalog_versions::{CatalogProject, CatalogVersions},
};

impl Discover {
    pub(super) fn bbsmc_download_button(
        &self,
        id: ElementId,
        project: CatalogProject,
        cx: &Context<'_, Self>,
    ) -> Button {
        compact_secondary_button(id, false, cx)
            .label(tr(cx, "modpack-install.open"))
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                let versions =
                    cx.new(|_| CatalogVersions::new(&project, None, view.events.clone()));
                versions.update(cx, CatalogVersions::load);
                show_download_links(project.name.clone(), versions, window, cx);
            }))
    }
}

fn show_download_links(
    name: String,
    versions: Entity<CatalogVersions>,
    window: &mut Window,
    cx: &mut App,
) {
    open_quiet_dialog(window, cx, move |surface, _, cx| {
        let links = versions
            .read(cx)
            .selected()
            .map(|version| version_links(version, cx));
        surface
            .title(tr(cx, "discover.bbsmc-download.title"))
            .child(
                v_flex()
                    .gap_3()
                    .child(Label::new(name.clone()))
                    .child(versions.clone())
                    .children(links),
            )
    });
}

fn version_links(version: &VersionSummary, cx: &App) -> impl IntoElement + use<> {
    let downloads = version.external_downloads();
    let note = if downloads.is_empty() {
        "discover.bbsmc-download.unavailable"
    } else {
        "discover.bbsmc-download.description"
    };
    v_flex()
        .gap_2()
        .child(muted(tr(cx, note), cx))
        .when(!downloads.is_empty(), |content| {
            content.child(
                v_flex()
                    .id("bbsmc-download-links")
                    .max_h_48()
                    .overflow_y_scrollbar()
                    .gap_2()
                    .children(downloads.iter().map(|download| download_link(download, cx))),
            )
        })
}

fn download_link(download: &ExternalDownload, cx: &App) -> Link {
    let label = match download.site() {
        DownloadSite::Baidu => tr(cx, "discover.bbsmc-download.baidu").to_owned(),
        DownloadSite::Quark => tr(cx, "discover.bbsmc-download.quark").to_owned(),
        DownloadSite::Xunlei => tr(cx, "discover.bbsmc-download.xunlei").to_owned(),
        DownloadSite::BbsMcCdn(name) => {
            interpolate(tr(cx, "discover.bbsmc-download.cdn"), &[("name", name)])
        }
    };
    let url = download.url().as_str().to_owned();
    let ring = cx.theme().ring;
    Link::new(ElementId::Name(url.clone().into()))
        .href(url)
        .text_color(cx.theme().link)
        .text_decoration_1()
        .cursor_pointer()
        .focus_visible(move |style| style.border_1().border_color(ring))
        .accessibility_label(label.clone())
        .open_with(|url, _, _, cx| cx.open_url(url))
        .child(label)
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/discover/view/bbsmc_download.rs"]
mod tests;
