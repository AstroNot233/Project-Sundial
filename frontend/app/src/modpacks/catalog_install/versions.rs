// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    content_catalog::{Lookup, Page, PageCursor, Query, ReleaseChannel, VersionSummary},
    discovery::lookup,
    modpacks::ModpackClient,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, AsyncApp, Context, Div, QuietMenu, QuietMenuItem, WeakEntity,
    cart_field_trigger, compact_secondary_button, quiet_dropdown, v_flex,
};
use futures::channel::oneshot;

use super::{CatalogForm, CatalogProject, error_note};
use crate::i18n::{interpolate, tr};

/// Keeps the version list usable inside a compact desktop window.
const VERSION_MENU_HEIGHT: axlauncher_ui::Rems = axlauncher_ui::rems(22.5);

pub(super) struct Versions {
    entries: Vec<VersionSummary>,
    selected: Option<String>,
    preferred: Option<String>,
    explicit: bool,
    next: Option<PageCursor>,
    error: Option<String>,
    request: Option<oneshot::Sender<()>>,
}

impl Versions {
    pub(super) fn new(project: &CatalogProject) -> Self {
        let preferred = project.preferred.clone().filter(|version| {
            version.project_id == project.project_id
                && ModpackClient::can_install_version(project.provider, version)
        });
        let selected = preferred.as_ref().map(|version| version.id.clone());
        let preferred_id = project.preferred.as_ref().map(|version| version.id.clone());
        Self {
            entries: preferred.into_iter().collect(),
            explicit: selected.is_some(),
            selected,
            preferred: preferred_id,
            next: None,
            error: None,
            request: None,
        }
    }

    pub(super) fn selected(&self) -> Option<&VersionSummary> {
        self.entries
            .iter()
            .find(|version| self.selected.as_ref() == Some(&version.id))
    }

    fn begin(
        &mut self,
        cursor: Option<PageCursor>,
        project: &CatalogProject,
    ) -> Option<(Query, oneshot::Receiver<()>)> {
        if self.request.is_some() {
            return None;
        }
        let (sender, canceled) = oneshot::channel();
        self.request = Some(sender);
        self.error = None;
        let query = Query::Versions {
            project_id: project.project_id.clone(),
            cursor,
        };
        Some((query, canceled))
    }

    fn finish(&mut self, result: Result<Lookup, String>, project: &CatalogProject, cx: &App) {
        self.request = None;
        match result {
            Ok(Lookup::Versions(page)) => self.append(page, project),
            Err(error) => self.error = Some(error),
            _ => self.error = Some(tr(cx, "discover.invalid-result").into()),
        }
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
            return Some(Footer::Retry(text, self.next.clone()));
        }
        if let Some(next) = &self.next {
            return Some(Footer::More(next.clone()));
        }
        (self.request.is_none() && self.entries.is_empty()).then_some(Footer::Empty)
    }

    fn append(&mut self, page: Page<VersionSummary>, project: &CatalogProject) {
        for version in page.items.into_iter().filter(|entry| {
            entry.project_id == project.project_id
                && ModpackClient::can_install_version(project.provider, entry)
        }) {
            self.push(version);
        }
        self.next = page.next;
        if !self.explicit {
            let preferred = self
                .entries
                .iter()
                .find(|version| self.preferred.as_ref() == Some(&version.id));
            let stable = self
                .entries
                .iter()
                .find(|version| version.channel == Some(ReleaseChannel::Release));
            self.selected = preferred
                .or(stable)
                .or(self.entries.first())
                .map(|version| version.id.clone());
        }
    }

    fn push(&mut self, version: VersionSummary) {
        if !self.entries.iter().any(|entry| entry.id == version.id) {
            self.entries.push(version);
        }
    }
}

struct VersionChoice {
    id: String,
    label: String,
    detail: String,
    checked: bool,
}

enum Footer {
    Loading,
    Retry(String, Option<PageCursor>),
    More(PageCursor),
    Empty,
}

impl CatalogForm {
    pub(super) fn load_versions(&mut self, cursor: Option<PageCursor>, cx: &mut Context<'_, Self>) {
        let Some((query, canceled)) = self.versions.begin(cursor, &self.project) else {
            return;
        };
        let reply = lookup(
            &self.events,
            Some(self.paths.clone()),
            self.project.provider,
            query,
            async move {
                match canceled.await {
                    Ok(()) | Err(oneshot::Canceled) => (),
                }
            },
        );
        cx.spawn(async move |form, cx| {
            let result = reply.await.map_err(|error| error.to_string());
            Self::apply_versions(form, result, cx);
        })
        .detach();
        cx.refresh_windows();
    }

    fn finish_versions(&mut self, result: Result<Lookup, String>, cx: &mut Context<'_, Self>) {
        self.versions.finish(result, &self.project, cx);
        cx.refresh_windows();
    }

    pub(super) fn version_picker(&self, cx: &Context<'_, Self>) -> AnyElement {
        let (trigger, choices) = self.versions.picker(cx);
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

    pub(super) fn version_footer(&self, cx: &Context<'_, Self>) -> Option<Div> {
        Some(match self.versions.footer(cx)? {
            Footer::Loading => v_flex().child(axlauncher_ui::cart_note(
                tr(cx, "discover.loading"),
                axlauncher_ui::NoteTone::Muted,
                None,
                cx,
            )),
            Footer::Retry(text, cursor) => v_flex()
                .gap_2()
                .items_start()
                .child(error_note(text, cx))
                .child(Self::page_button("modpack-panel.retry", cursor, cx)),
            Footer::More(cursor) => v_flex().items_start().child(Self::page_button(
                "modpack-install.more",
                Some(cursor),
                cx,
            )),
            Footer::Empty => {
                v_flex().child(error_note(tr(cx, "discover.no-versions").to_owned(), cx))
            }
        })
    }

    fn page_button(
        label: &'static str,
        cursor: Option<PageCursor>,
        cx: &Context<'_, Self>,
    ) -> axlauncher_ui::Button {
        compact_secondary_button("modpack-install-load-versions", false, cx)
            .label(tr(cx, label))
            .on_click(cx.listener(move |form, _, _, cx| form.load_versions(cursor.clone(), cx)))
    }

    fn apply_versions(form: WeakEntity<Self>, result: Result<Lookup, String>, cx: &mut AsyncApp) {
        if let Err(error) = form.update(cx, |form, cx| form.finish_versions(result, cx)) {
            tracing::debug!(%error, "version lookup settled after the install form closed");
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
                    .subtitle(choice.detail.clone())
                    .checked(choice.checked)
                    .on_click(move |_, cx| Self::select_version(&view, &id, cx)),
            )
        })
    }

    fn select_version(view: &WeakEntity<Self>, version: &str, cx: &mut App) {
        match view.update(cx, |form, _| form.versions.select(version)) {
            Ok(true) => cx.refresh_windows(),
            Ok(false) => (),
            Err(error) => {
                tracing::debug!(%error, "version picked after the modpack install dialog closed")
            }
        }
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
