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

impl CatalogForm {
    pub(super) fn load_versions(&mut self, cursor: Option<PageCursor>, cx: &mut Context<'_, Self>) {
        if self.versions.request.is_some() {
            return;
        }
        let (sender, canceled) = oneshot::channel();
        self.versions.request = Some(sender);
        self.versions.error = None;
        let query = Query::Versions {
            project_id: self.project.project_id.clone(),
            cursor,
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
            apply_versions(form, result, cx);
        })
        .detach();
        cx.refresh_windows();
    }

    fn finish_versions(&mut self, result: Result<Lookup, String>, cx: &mut Context<'_, Self>) {
        self.versions.request = None;
        match result {
            Ok(Lookup::Versions(page)) => self.versions.append(page, &self.project),
            Err(error) => self.versions.error = Some(error),
            _ => self.versions.error = Some(tr(cx, "discover.invalid-result").into()),
        }
        cx.refresh_windows();
    }

    pub(super) fn version_picker(&self, cx: &Context<'_, Self>) -> AnyElement {
        let versions = &self.versions;
        let label = if versions.request.is_some() {
            "discover.loading"
        } else {
            "modpack-install.select-version"
        };
        let (number, detail) = versions.selected().map_or_else(
            || (tr(cx, label).into(), None),
            |version| {
                (
                    version.number.clone(),
                    Some(version_detail(version, cx).into()),
                )
            },
        );
        let disabled = versions.entries.is_empty();
        let trigger = cart_field_trigger("modpack-install-version", number, detail, disabled, cx);
        let choices: Vec<_> = versions
            .entries
            .iter()
            .map(|version| {
                (
                    version.id.clone(),
                    version.number.clone(),
                    version_detail(version, cx),
                )
            })
            .collect();
        let selected = versions.selected.clone();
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
                version_items(menu, &choices, selected.as_deref(), &view)
            },
        )
    }

    pub(super) fn version_footer(&self, cx: &Context<'_, Self>) -> Option<Div> {
        let versions = &self.versions;
        if versions.request.is_some() && !versions.entries.is_empty() {
            return Some(v_flex().child(axlauncher_ui::cart_note(
                tr(cx, "discover.loading"),
                axlauncher_ui::NoteTone::Muted,
                None,
                cx,
            )));
        }
        if let Some(error) = &versions.error {
            let text = interpolate(tr(cx, "modpack-install.load-failed"), &[("reason", error)]);
            return Some(
                v_flex()
                    .gap_2()
                    .items_start()
                    .child(error_note(text, cx))
                    .child(self.page_button("modpack-panel.retry", cx)),
            );
        }
        if versions.next.is_some() {
            return Some(
                v_flex()
                    .items_start()
                    .child(self.page_button("modpack-install.more", cx)),
            );
        }
        (versions.request.is_none() && versions.entries.is_empty())
            .then(|| v_flex().child(error_note(tr(cx, "discover.no-versions").to_owned(), cx)))
    }

    fn page_button(&self, label: &'static str, cx: &Context<'_, Self>) -> axlauncher_ui::Button {
        compact_secondary_button("modpack-install-load-versions", false, cx)
            .label(tr(cx, label))
            .on_click(
                cx.listener(|form, _, _, cx| form.load_versions(form.versions.next.clone(), cx)),
            )
    }
}

fn apply_versions(
    form: WeakEntity<CatalogForm>,
    result: Result<Lookup, String>,
    cx: &mut AsyncApp,
) {
    if let Err(error) = form.update(cx, |form, cx| form.finish_versions(result, cx)) {
        tracing::debug!(%error, "version lookup settled after the install form closed");
    }
}

fn version_items(
    menu: QuietMenu,
    choices: &[(String, String, String)],
    selected: Option<&str>,
    view: &WeakEntity<CatalogForm>,
) -> QuietMenu {
    choices.iter().fold(menu, |menu, (id, label, detail)| {
        let checked = selected == Some(id);
        let (view, id) = (view.clone(), id.clone());
        menu.item(
            QuietMenuItem::new(label.clone())
                .subtitle(detail.clone())
                .checked(checked)
                .on_click(move |_, cx| select_version(&view, &id, cx)),
        )
    })
}

fn select_version(view: &WeakEntity<CatalogForm>, version: &str, cx: &mut App) {
    if let Err(error) = view.update(cx, |form, cx| {
        form.versions.selected = Some(version.to_owned());
        form.versions.explicit = true;
        cx.refresh_windows();
    }) {
        tracing::debug!(%error, "version picked after the modpack install dialog closed");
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
