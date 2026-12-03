// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::{
    DownloadOptions, DownloadSource, SettingsCommandError, SettingsReply, SettingsRequest,
    SettingsSnapshot, SourcePreference,
};
use axlauncher_scheduler::UiKey;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, IndexPath, IntoElement, Label, Select, SelectEvent, SelectItem,
    SelectState, SharedString, Window, v_flex,
};

use crate::i18n::tr;

use super::RootView;

const FALLEN_PROXY: UiKey = "settings.fallen-proxy";
const DOWNLOAD_SOURCE_METADATA: &str = "settings.download-source.metadata";
const DOWNLOAD_SOURCE_FILES: &str = "settings.download-source.files";
const DOWNLOAD_SOURCE_MAVEN: &str = "settings.download-source.maven-central";

fn download_source_key(source: DownloadSource) -> &'static str {
    match source {
        DownloadSource::MinecraftMetadata => DOWNLOAD_SOURCE_METADATA,
        DownloadSource::MinecraftFiles => DOWNLOAD_SOURCE_FILES,
        DownloadSource::MavenCentral => DOWNLOAD_SOURCE_MAVEN,
    }
}

#[derive(Clone, Copy)]
pub(in crate::panel) struct SourceOption(SourcePreference, &'static str);

impl SelectItem for SourceOption {
    type Value = SourcePreference;

    fn title(&self) -> SharedString {
        self.1.into()
    }

    fn value(&self) -> &SourcePreference {
        &self.0
    }
}

fn source_options(cx: &App) -> Vec<SourceOption> {
    vec![
        SourceOption(SourcePreference::Auto, tr(cx, "settings.sources.automatic")),
        SourceOption(
            SourcePreference::MirrorPreferred,
            tr(cx, "settings.sources.mirror"),
        ),
        SourceOption(
            SourcePreference::OfficialOnly,
            tr(cx, "settings.sources.official"),
        ),
    ]
}

pub(in crate::panel) type SourceSelect = Entity<SelectState<Vec<SourceOption>>>;

fn current_source(source: DownloadSource, settings: Option<&SettingsSnapshot>) -> SourcePreference {
    settings.map_or(SourcePreference::default(), |settings| {
        settings.service_sources().preference(source)
    })
}

fn new_source_select(
    source: DownloadSource,
    settings: Option<&SettingsSnapshot>,
    window: &mut Window,
    cx: &mut App,
) -> SourceSelect {
    let value = current_source(source, settings);
    let options = source_options(cx);
    let index = options.iter().position(|option| option.0 == value);
    cx.new(|cx| SelectState::new(options, index.map(IndexPath::new), window, cx))
}

pub(in crate::panel) struct DownloadSources {
    pub(in crate::panel) metadata: SourceSelect,
    pub(in crate::panel) files: SourceSelect,
    pub(in crate::panel) maven_central: SourceSelect,
    pub(in crate::panel) error: Option<String>,
}

impl DownloadSources {
    fn new(settings: Option<&SettingsSnapshot>, window: &mut Window, cx: &mut App) -> Self {
        Self {
            metadata: new_source_select(DownloadSource::MinecraftMetadata, settings, window, cx),
            files: new_source_select(DownloadSource::MinecraftFiles, settings, window, cx),
            maven_central: new_source_select(DownloadSource::MavenCentral, settings, window, cx),
            error: None,
        }
    }

    pub(super) fn refresh_language(&self, window: &mut Window, cx: &mut App) {
        for (_, select) in self.selectors() {
            refresh_source_options(select, window, cx);
        }
    }

    fn sync(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (field, select) in self.selectors() {
            sync_select(select, current_source(field, settings), window, cx);
        }
        self.error = error;
    }

    fn selectors(&self) -> [(DownloadSource, &SourceSelect); 3] {
        [
            (DownloadSource::MinecraftMetadata, &self.metadata),
            (DownloadSource::MinecraftFiles, &self.files),
            (DownloadSource::MavenCentral, &self.maven_central),
        ]
    }
}

fn refresh_source_options(select: &SourceSelect, window: &mut Window, cx: &mut App) {
    select.update(cx, |state, cx| {
        state.set_items(source_options(cx), window, cx)
    });
}

fn sync_select(select: &SourceSelect, value: SourcePreference, window: &mut Window, cx: &mut App) {
    if select.read(cx).selected_value() == Some(&value) {
        return;
    }
    select.update(cx, |select, cx| {
        select.set_selected_value(&value, window, cx);
        cx.notify();
    });
}

type ApplySettings<R> =
    fn(&mut R, Result<SettingsSnapshot, SettingsCommandError>, &mut Window, &mut Context<'_, R>);

impl RootView {
    pub(in crate::panel) fn new_download_sources(
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> DownloadSources {
        let sources = DownloadSources::new(settings, window, cx);
        for (field, select) in sources.selectors() {
            Self::watch_source(field, select, window, cx);
        }
        sources
    }

    fn watch_source(
        field: DownloadSource,
        select: &SourceSelect,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.subscribe_in(
            select,
            window,
            move |view, _, event, window, cx| match event {
                SelectEvent::Confirm(Some(value)) => {
                    view.save_download_source(field, *value, window, cx)
                }
                SelectEvent::Confirm(None) => (),
            },
        )
        .detach();
    }

    pub(in crate::panel) fn reload_sources(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.download_sources
            .sync(self.settings.as_ref(), None, window, cx);
    }

    fn save_download_source(
        &mut self,
        field: DownloadSource,
        value: SourcePreference,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(service) = self
            .settings_client
            .clone()
            .filter(|_| !self.settings_readonly())
        else {
            self.reload_sources(window, cx);
            return;
        };
        if current_source(field, self.settings.as_ref()) == value {
            self.reload_sources(window, cx);
            cx.notify();
            return;
        }

        self.submit_settings(
            download_source_key(field),
            service.submit(SettingsRequest::DownloadSource(field, value)),
            Self::apply_source_save,
            window,
            cx,
        );
    }

    pub(in crate::panel) fn save_fallen_proxy(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(service) = self
            .settings_client
            .clone()
            .filter(|_| !self.settings_readonly())
        else {
            return;
        };
        self.submit_settings(
            FALLEN_PROXY,
            service.submit(SettingsRequest::FallenProxy(enabled)),
            Self::apply_proxy_save,
            window,
            cx,
        );
    }

    fn apply_source_save(
        &mut self,
        saved: Result<SettingsSnapshot, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.finish_source_save(saved, window, cx);
    }

    fn apply_proxy_save(
        &mut self,
        saved: Result<SettingsSnapshot, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if saved.is_ok() {
            self.invalidate_inspection();
        }
        self.finish_source_save(saved, window, cx);
    }

    fn finish_source_save(
        &mut self,
        saved: Result<SettingsSnapshot, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let error = match saved {
            Ok(settings) => {
                self.set_settings(Some(settings), cx);
                None
            }
            Err(error) => Some(format!("Could not save the source preference. {error}")),
        };
        self.download_sources
            .sync(self.settings.as_ref(), error, window, cx);
        cx.notify();
    }

    pub(in crate::panel) fn submit_settings(
        &self,
        key: UiKey,
        reply: SettingsReply,
        apply: ApplySettings<Self>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let view = cx.entity().downgrade();
        let mut async_window = window.to_async(cx);
        self.ui.submit_reliable(key, reply, move |result| {
            apply_reply(view, &mut async_window, key, result, apply);
        });
    }

    pub(in crate::panel) fn set_settings(
        &mut self,
        settings: Option<SettingsSnapshot>,
        cx: &mut Context<'_, Self>,
    ) {
        let options = DownloadOptions::from_snapshot(settings.as_ref());
        self.profile_creation.update(cx, |form, cx| {
            form.configure(self.paths.is_some(), options.clone(), cx)
        });
        self.download_debug.update(cx, |debug, cx| {
            debug.configure(self.paths.clone(), options, cx)
        });
        self.accounts.update(cx, |accounts, _| {
            accounts.configure_sign_in(settings.as_ref())
        });
        self.settings = settings;
    }
}

fn apply_reply<R: 'static>(
    view: axlauncher_ui::WeakEntity<R>,
    window: &mut axlauncher_ui::AsyncWindowContext,
    key: UiKey,
    result: Result<SettingsSnapshot, SettingsCommandError>,
    apply: ApplySettings<R>,
) {
    let rendered = view.update_in(window, |view, window, cx| {
        apply(view, result, window, cx);
        cx.notify();
    });
    if rendered.is_err() {
        tracing::debug!(key, "settings reply arrived after its view closed");
    }
}

pub(in crate::panel) fn source_select(
    label: &'static str,
    id: &'static str,
    select: &SourceSelect,
    disabled: bool,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .w_56()
        .child(Label::new(label).id(format!("{id}-label")).text_sm())
        .child(
            Select::new(select)
                .id(id)
                .accessibility_label(label)
                .disabled(disabled),
        )
}

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/panel/service_sources.rs"]
mod tests;
