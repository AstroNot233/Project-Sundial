// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Settings controls for the shared download worker.

use std::num::{NonZeroU32, NonZeroU64};

use axlauncher_core::desktop::settings::{SettingsCommandError, SettingsRequest, SettingsSnapshot};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Button, Context, Disableable, Entity, GroupBox, InputState, Label,
    NumberInput, Window, h_flex, v_flex,
};

use super::RootView;
use crate::i18n::tr;

pub(super) struct DownloadLimits {
    connections: Entity<InputState>,
    speed: Entity<InputState>,
    saving: bool,
    error: Option<String>,
}

impl DownloadLimits {
    pub(super) fn new(
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut axlauncher_ui::App,
    ) -> Self {
        let (connections, speed) = values(settings);
        Self {
            connections: new_field(connections.to_string(), window, cx),
            speed: new_field(speed.to_string(), window, cx),
            saving: false,
            error: None,
        }
    }

    pub(super) fn sync(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut axlauncher_ui::App,
    ) {
        let (connections, speed) = values(settings);
        self.connections.update(cx, |input, cx| {
            input.set_value(connections.to_string(), window, cx)
        });
        self.speed.update(cx, |input, cx| {
            input.set_value(speed.to_string(), window, cx)
        });
    }

    fn request(&self, cx: &axlauncher_ui::App) -> Option<SettingsRequest> {
        let connections = self
            .connections
            .read(cx)
            .value()
            .parse::<NonZeroU32>()
            .ok()?;
        let speed = self.speed.read(cx).value();
        let bytes = if speed.is_empty() {
            0
        } else {
            speed.parse::<u64>().ok()?
        };
        Some(SettingsRequest::DownloadLimits {
            connections,
            bytes_per_second: NonZeroU64::new(bytes),
        })
    }
}

fn values(settings: Option<&SettingsSnapshot>) -> (u32, u64) {
    let defaults = SettingsSnapshot::default();
    let settings = settings.unwrap_or(&defaults);
    (
        settings.download_connections().get(),
        settings.download_speed_limit().map_or(0, NonZeroU64::get),
    )
}

impl RootView {
    pub(in crate::panel) fn sync_download_limits(
        &mut self,
        saved: &SettingsSnapshot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if values(self.settings.as_ref()) != values(Some(saved)) {
            self.download_limits.sync(Some(saved), window, cx);
        }
    }

    fn save_download_limits(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(service) = self
            .settings_client
            .clone()
            .filter(|_| !self.settings_readonly())
        else {
            return;
        };
        let Some(request) = self.download_limits.request(cx) else {
            self.download_limits.error = Some(tr(cx, "settings.downloads.invalid").to_owned());
            cx.notify();
            return;
        };
        self.download_limits.saving = true;
        self.download_limits.error = None;
        self.submit_settings(
            "settings.downloads",
            service.submit(request),
            Self::finish_download_limits,
            window,
            cx,
        );
        cx.notify();
    }

    fn finish_download_limits(
        &mut self,
        result: Result<(), SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.download_limits.saving = false;
        self.download_limits.error = result.err().map(|error| error.to_string());
        if self.download_limits.error.is_none() {
            self.download_limits
                .sync(self.settings.as_ref(), window, cx);
        }
        cx.notify();
    }

    pub(super) fn render_download_limits(&self, cx: &Context<'_, Self>) -> AnyElement {
        let limits = &self.download_limits;
        let disabled = self.settings_readonly() || limits.saving;
        let connections = tr(cx, "settings.downloads.connections");
        let speed = tr(cx, "settings.downloads.speed");
        GroupBox::new()
            .id("download-limits")
            .title(tr(cx, "settings.downloads.title"))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_4()
                            .flex_wrap()
                            .child(limit_field(
                                "download-connections",
                                connections,
                                &limits.connections,
                                disabled,
                            ))
                            .child(limit_field(
                                "download-speed-limit",
                                speed,
                                &limits.speed,
                                disabled,
                            )),
                    )
                    .child(
                        Label::new(tr(cx, "settings.downloads.unlimited"))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        h_flex().child(
                            Button::new("save-download-limits")
                                .label(tr(cx, "settings.downloads.save"))
                                .disabled(disabled)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.save_download_limits(window, cx)
                                })),
                        ),
                    )
                    .when_some(limits.error.clone(), |column, error| {
                        column.child(Label::new(error).text_sm().text_color(cx.theme().danger))
                    }),
            )
            .into_any_element()
    }
}

fn new_field(
    value: String,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(value)
            .validate(|text, _| text.bytes().all(|byte| byte.is_ascii_digit()))
    })
}

fn limit_field(
    id: &'static str,
    label: &'static str,
    input: &Entity<InputState>,
    disabled: bool,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .w_56()
        .child(Label::new(label).id(id).text_sm())
        .child(
            NumberInput::new(input)
                .accessibility_label(label)
                .disabled(disabled),
        )
}
