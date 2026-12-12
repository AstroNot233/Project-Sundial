// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    bootstrap::DataRoot,
    content_catalog::{Lookup, Page, PageCursor, Provider, Query, ReleaseChannel, VersionSummary},
    discovery::lookup,
    events::DesktopEvents,
    modpacks::ModpackClient,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, AsyncApp, Context, Div, ElementId, IntoElement, NoteTone, QuietMenu,
    QuietMenuItem, Render, WeakEntity, Window, cart_field, cart_field_trigger, cart_note,
    compact_secondary_button, quiet_dropdown, v_flex,
};
use futures::channel::oneshot;

use crate::i18n::{interpolate, tr};

/// Keeps the version list usable inside a compact desktop window.
const VERSION_MENU_HEIGHT: axlauncher_ui::Rems = axlauncher_ui::rems(22.5);

#[derive(Clone)]
pub(crate) struct CatalogProject {
    pub(crate) provider: Provider,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) preferred: Option<VersionSummary>,
    pub(crate) alternatives: Option<(Provider, String)>,
}

/// Version selection and paged lookup for catalog install and download dialogs.
pub(crate) struct CatalogVersions {
    provider: Provider,
    project_id: String,
    paths: Option<DataRoot>,
    events: DesktopEvents,
    entries: Vec<VersionSummary>,
    selected: Option<String>,
    preferred: Option<String>,
    explicit: bool,
    next: Option<PageCursor>,
    error: Option<String>,
    request: Option<oneshot::Sender<()>>,
}

impl CatalogVersions {
    pub(crate) fn new(
        project: &CatalogProject,
        paths: Option<DataRoot>,
        events: DesktopEvents,
    ) -> Self {
        let preferred = project
            .preferred
            .as_ref()
            .filter(|version| accepts_version(project.provider, &project.project_id, version))
            .cloned();
        let selected = preferred.as_ref().map(|version| version.id.clone());
        let preferred_id = project.preferred.as_ref().map(|version| version.id.clone());
        Self {
            provider: project.provider,
            project_id: project.project_id.clone(),
            paths,
            events,
            entries: preferred.into_iter().collect(),
            explicit: selected.is_some(),
            selected,
            preferred: preferred_id,
            next: None,
            error: None,
            request: None,
        }
    }

    pub(crate) fn selected(&self) -> Option<&VersionSummary> {
        self.entries
            .iter()
            .find(|version| self.selected.as_ref() == Some(&version.id))
    }

    pub(super) fn for_project(&self, project: &CatalogProject) -> Self {
        Self::new(project, self.paths.clone(), self.events.clone())
    }

    fn finish(&mut self, result: Result<Lookup, String>, cx: &mut Context<'_, Self>) {
        self.request = None;
        match result {
            Ok(Lookup::Versions(page)) => self.append(page),
            Err(error) => self.error = Some(error),
            _ => self.error = Some(tr(cx, "discover.invalid-result").into()),
        }
        cx.refresh_windows();
    }

    fn select(&mut self, version: &str) -> bool {
        if !self.entries.iter().any(|entry| entry.id == version) {
            return false;
        }
        self.selected = Some(version.to_owned());
        self.explicit = true;
        true
    }

    fn picker(&self, cx: &App) -> (axlauncher_ui::Button, Vec<VersionChoice>) {
        let label = if self.request.is_some() {
            "discover.loading"
        } else {
            "modpack-install.select-version"
        };
        let (number, detail) = self.selected().map_or_else(
            || (tr(cx, label).into(), None),
            |entry| (entry.number.clone(), Some(version_detail(entry, cx).into())),
        );
        let trigger = cart_field_trigger(
            "modpack-install-version",
            number,
            detail,
            self.entries.is_empty(),
            cx,
        );
        let choices = self
            .entries
            .iter()
            .map(|entry| VersionChoice {
                id: entry.id.clone(),
                label: entry.number.clone(),
                detail: version_detail(entry, cx),
                checked: self.selected.as_ref() == Some(&entry.id),
            })
            .collect();
        (trigger, choices)
    }

    fn footer(&self, cx: &App) -> Option<Footer> {
        if self.request.is_some() && !self.entries.is_empty() {
            return Some(Footer::Loading);
        }
        if let Some(error) = &self.error {
            let text = interpolate(tr(cx, "modpack-install.load-failed"), &[("reason", error)]);
            return Some(Footer::Retry(text));
        }
        if self.next.is_some() {
            return Some(Footer::More);
        }
        (self.request.is_none() && self.entries.is_empty()).then_some(Footer::Empty)
    }

    fn append(&mut self, page: Page<VersionSummary>) {
        for version in page.items {
            self.push_version(version);
        }
        self.next = page.next;
        if !self.explicit {
            let preferred = self
                .entries
                .iter()
                .find(|version| self.preferred.as_ref() == Some(&version.id));
            let recommended = self.entries.iter().find(|version| match self.provider {
                Provider::BbsMc => !version.external_downloads().is_empty(),
                _ => version.channel == Some(ReleaseChannel::Release),
            });
            self.selected = preferred
                .or(recommended)
                .or(self.entries.first())
                .map(|version| version.id.clone());
        }
    }

    fn push_version(&mut self, version: VersionSummary) {
        if accepts_version(self.provider, &self.project_id, &version)
            && !self.entries.iter().any(|entry| entry.id == version.id)
        {
            self.entries.push(version);
        }
    }
}

fn accepts_version(provider: Provider, project_id: &str, version: &VersionSummary) -> bool {
    version.project_id == project_id
        && (provider == Provider::BbsMc || ModpackClient::can_install_version(provider, version))
}

struct VersionChoice {
    id: String,
    label: String,
    detail: String,
    checked: bool,
}

enum Footer {
    Loading,
    Retry(String),
    More,
    Empty,
}

impl CatalogVersions {
    pub(crate) fn load(&mut self, cx: &mut Context<'_, Self>) {
        if self.request.is_some() {
            return;
        }
        let (sender, canceled) = oneshot::channel();
        self.request = Some(sender);
        self.error = None;
        let reply = lookup(
            &self.events,
            self.paths.clone(),
            Query::Versions {
                provider: self.provider,
                project_id: self.project_id.clone(),
                cursor: self.next.clone(),
            },
            async move {
                match canceled.await {
                    Ok(()) | Err(oneshot::Canceled) => (),
                }
            },
        );
        cx.spawn(async move |view, cx| {
            let result = reply.await.map_err(|error| error.to_string());
            Self::apply_versions(view, result, cx);
        })
        .detach();
        cx.refresh_windows();
    }

    fn version_picker(&self, cx: &Context<'_, Self>) -> AnyElement {
        let (trigger, choices) = self.picker(cx);
        let disabled = choices.is_empty();
        let view = cx.entity().downgrade();
        quiet_dropdown(
            trigger,
            Anchor::TopLeft,
            disabled,
            move |menu, window, cx| {
                let menu = menu
                    .searchable(tr(cx, "modpack-install.search-versions"), window, cx)
                    .scrollable(true)
                    .max_h(VERSION_MENU_HEIGHT.to_pixels(window.rem_size()));
                Self::version_items(menu, &choices, &view)
            },
        )
    }

    fn version_footer(&self, cx: &Context<'_, Self>) -> Option<Div> {
        Some(match self.footer(cx)? {
            Footer::Loading => v_flex().child(axlauncher_ui::cart_note(
                tr(cx, "discover.loading"),
                axlauncher_ui::NoteTone::Muted,
                None,
                cx,
            )),
            Footer::Retry(text) => v_flex()
                .gap_2()
                .items_start()
                .child(cart_note(text, NoteTone::Danger, None, cx))
                .child(Self::page_button("modpack-panel.retry", cx)),
            Footer::More => v_flex()
                .items_start()
                .child(Self::page_button("modpack-install.more", cx)),
            Footer::Empty => v_flex().child(cart_note(
                tr(cx, "discover.no-versions"),
                NoteTone::Danger,
                None,
                cx,
            )),
        })
    }

    fn page_button(label: &'static str, cx: &Context<'_, Self>) -> axlauncher_ui::Button {
        compact_secondary_button("modpack-install-load-versions", false, cx)
            .label(tr(cx, label))
            .on_click(cx.listener(|view, _, _, cx| view.load(cx)))
    }

    fn apply_versions(view: WeakEntity<Self>, result: Result<Lookup, String>, cx: &mut AsyncApp) {
        if let Err(error) = view.update(cx, |view, cx| view.finish(result, cx)) {
            tracing::debug!(%error, "version lookup settled after the catalog dialog closed");
        }
    }

    fn version_items(
        menu: QuietMenu,
        choices: &[VersionChoice],
        view: &WeakEntity<Self>,
    ) -> QuietMenu {
        choices.iter().fold(menu, |menu, choice| {
            let (view, id) = (view.clone(), choice.id.clone());
            menu.item(
                QuietMenuItem::new(choice.label.clone())
                    .id(ElementId::Name(id.clone().into()))
                    .subtitle(choice.detail.clone())
                    .checked(choice.checked)
                    .on_click(move |_, cx| Self::select_version(&view, &id, cx)),
            )
        })
    }

    fn select_version(view: &WeakEntity<Self>, version: &str, cx: &mut App) {
        match view.update(cx, |view, _| view.select(version)) {
            Ok(true) => cx.refresh_windows(),
            Ok(false) => (),
            Err(error) => {
                tracing::debug!(%error, "version picked after the modpack install dialog closed")
            }
        }
    }
}

impl Render for CatalogVersions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(cart_field(
                tr(cx, "modpack-install.version"),
                self.version_picker(cx),
                cx,
            ))
            .children(self.version_footer(cx))
    }
}

fn version_detail(version: &VersionSummary, cx: &App) -> String {
    let channel = version.channel.map(|channel| {
        tr(
            cx,
            match channel {
                ReleaseChannel::Release => "discover.channel.release",
                ReleaseChannel::Beta => "discover.channel.beta",
                ReleaseChannel::Alpha => "discover.channel.alpha",
            },
        )
    });
    channel
        .into_iter()
        .chain(version.game_versions.iter().map(String::as_str))
        .chain(version.loaders.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(tr(cx, "modpack-install.detail-separator"))
}
