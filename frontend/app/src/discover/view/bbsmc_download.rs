// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    content_catalog::{DownloadSite, ExternalDownload, Lookup, Provider, Query, VersionSummary},
    discovery::lookup,
    events::DesktopEvents,
};
use axlauncher_ui::kit::base::Link;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, AsyncApp, Button, Context, ElementId, Entity, IntoElement, Label, Render,
    ScrollableElement, Task, WeakEntity, Window, compact_secondary_button, open_quiet_dialog,
    v_flex,
};
use futures::channel::oneshot;

use super::{Discover, error_label, muted};
use crate::i18n::{interpolate, tr};

impl Discover {
    pub(super) fn bbsmc_download_button(
        &self,
        id: ElementId,
        project_id: String,
        name: String,
        version: Option<&VersionSummary>,
        cx: &Context<'_, Self>,
    ) -> Button {
        let version = version.cloned();
        compact_secondary_button(id, false, cx)
            .label(tr(cx, "modpack-install.open"))
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                let dialog = cx.new(|cx| match &version {
                    Some(version) => DownloadLinks::ready(version.clone()),
                    None => DownloadLinks::load(&view.events, project_id.clone(), cx),
                });
                show_download_links(name.clone(), dialog, window, cx);
            }))
    }
}

fn show_download_links(
    name: String,
    dialog: Entity<DownloadLinks>,
    window: &mut Window,
    cx: &mut App,
) {
    open_quiet_dialog(window, cx, move |surface, _, cx| {
        surface
            .title(tr(cx, "discover.bbsmc-download.title"))
            .child(
                v_flex()
                    .gap_2()
                    .child(Label::new(name.clone()))
                    .child(dialog.clone()),
            )
    });
}

struct DownloadLinks {
    state: State,
    _load: Option<(Task<()>, oneshot::Sender<()>)>,
}

enum State {
    Loading,
    Loaded(Option<VersionSummary>),
    Failed(String),
    Unexpected,
}

impl DownloadLinks {
    fn ready(version: VersionSummary) -> Self {
        Self {
            state: State::Loaded(Some(version)),
            _load: None,
        }
    }

    fn load(events: &DesktopEvents, project_id: String, cx: &mut Context<'_, Self>) -> Self {
        let (cancel, cancelled) = oneshot::channel();
        let reply = lookup(
            events,
            None,
            Provider::BbsMc,
            Query::Versions {
                project_id,
                cursor: None,
            },
            async move {
                match cancelled.await {
                    Ok(()) | Err(oneshot::Canceled) => (),
                }
            },
        );
        let task = cx.spawn(async move |dialog, cx| {
            let state = match reply.await {
                Ok(Lookup::Versions(page)) => State::Loaded(page.items.into_iter().next()),
                Ok(_) => State::Unexpected,
                Err(error) => State::Failed(error.to_string()),
            };
            Self::finish(dialog, state, cx);
        });
        Self {
            state: State::Loading,
            _load: Some((task, cancel)),
        }
    }

    fn finish(dialog: WeakEntity<Self>, state: State, cx: &mut AsyncApp) {
        if let Err(error) = dialog.update(cx, |dialog, cx| {
            dialog.state = state;
            cx.notify();
        }) {
            tracing::debug!(%error, "BBSMC download dialog closed before its lookup completed");
        }
    }
}

impl Render for DownloadLinks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        match &self.state {
            State::Loading => muted(tr(cx, "discover.loading"), cx).into_any_element(),
            State::Loaded(Some(version)) => version_links(version, cx).into_any_element(),
            State::Loaded(None) => muted(tr(cx, "discover.no-versions"), cx).into_any_element(),
            State::Failed(error) => error_label(error, cx).into_any_element(),
            State::Unexpected => {
                error_label(tr(cx, "discover.invalid-result"), cx).into_any_element()
            }
        }
    }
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
        .child(Label::new(version.number.clone()).text_sm())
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
