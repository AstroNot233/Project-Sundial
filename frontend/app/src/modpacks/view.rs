// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;
use std::io;

use axlauncher_core::desktop::instance_settings::validate_folder_name;
use axlauncher_core::desktop::modpacks::{ModpackClient, ModpackInspectView, ModpackResume};
use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_scheduler::FrontendScheduler;

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Context, Disableable, Entity,
    EventEmitter, FocusHandle, InputState, IntoElement, KeyDownEvent, Label, Pagination, Render,
    Window, h_flex, v_flex,
};

use super::attempts::{Attempt, AttemptKey, ModpackAttempts};
use super::destination::Destination;
use crate::i18n::tr;

mod controls;
mod inspection;
mod install;
mod manual;
pub(crate) mod options_list;
mod progress;
use controls::{option_checkbox, preview_title, restricted_download_option};
pub(crate) use manual::ManualDownloads;
pub(crate) use progress::Progress;
pub(crate) use progress::mib_number;

pub(crate) enum ImportEvent {
    InstallRequested,
}

impl EventEmitter<ImportEvent> for ModpackImport {}

const OPTIONAL_PAGE_SIZE: usize = 10;

pub(crate) struct ModpackImport {
    client: ModpackClient,
    attempts: Entity<ModpackAttempts>,
    ui: FrontendScheduler,
    focus_scope: FocusHandle,
    trigger: FocusHandle,
    preview_focus: FocusHandle,
    folder_name: Entity<InputState>,
    destination: Destination,
    generation: u64,
    state: State,
    error: Option<String>,
    root_data_packs: bool,
    enabled: bool,
}

enum State {
    Idle,
    Inspecting,
    Preview(Preview),
}

struct Preview {
    pack: ModpackInspectView,
    selected: BTreeSet<String>,
    auto_download_restricted: bool,
    attempt: Option<AttemptKey>,
    page: usize,
}

impl Preview {
    fn new(pack: ModpackInspectView) -> Self {
        Self {
            pack,
            selected: BTreeSet::new(),
            auto_download_restricted: true,
            attempt: None,
            page: 1,
        }
    }
}

impl ModpackImport {
    pub(crate) fn new(
        client: ModpackClient,
        attempts: Entity<ModpackAttempts>,
        ui: FrontendScheduler,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let folder_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Enter a folder name"));
        cx.observe(&folder_name, Self::edit_folder).detach();
        cx.subscribe_in(&attempts, window, Self::attempt_event)
            .detach();
        Self {
            client,
            attempts,
            ui,
            focus_scope: cx.focus_handle(),
            trigger: cx.focus_handle(),
            preview_focus: cx.focus_handle(),
            folder_name,
            destination: Destination::new(window, cx),
            generation: 0,
            state: State::Idle,
            error: None,
            root_data_packs: false,
            enabled: false,
        }
    }
}

impl Render for ModpackImport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let state = &self.state;
        let danger = cx.theme().danger;
        v_flex()
            .track_focus(&self.focus_scope)
            .gap_2()
            .child(
                h_flex().child(
                    Button::new("choose-modpack")
                        .label(tr(cx, "modpacks.import"))
                        .track_focus(&self.trigger)
                        .loading(matches!(state, State::Inspecting))
                        .disabled(!self.enabled || !matches!(state, State::Idle))
                        .on_click(
                            cx.listener(|view, _, window, cx| view.choose_modpack(window, cx)),
                        ),
                ),
            )
            .when_some(
                match state {
                    State::Preview(preview) => Some(preview),
                    _ => None,
                },
                |column, preview| column.child(self.render_modpack_preview(preview, cx)),
            )
            .when_some(self.error.clone(), |column, error| {
                column.child(Label::new(error).text_sm().text_color(danger))
            })
            .when(self.root_data_packs, |column| {
                column.child(controls::data_pack_notice(cx))
            })
            .into_any_element()
    }
}

impl ModpackImport {
    fn render_modpack_preview(&self, preview: &Preview, cx: &mut Context<'_, Self>) -> AnyElement {
        let pack = &preview.pack;
        let attempts = self.attempts.read(cx);
        let attempt = preview.attempt.and_then(|key| attempts.get(key));
        let progress = attempt.and_then(Attempt::progress);
        let pending = attempt.and_then(Attempt::resume);
        let manual = attempt.and_then(Attempt::manual).cloned();
        let waiting = pending.is_some();
        let picking = attempt.is_some_and(|attempt| attempt.picking(cx));
        let has_manual = manual.is_some();
        let locked = progress.is_some() || waiting;
        let invalid_name = self.profile_folder(cx).err();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .gap_2()
            .on_key_down(cx.listener(Self::modpack_key))
            .child(Label::new(preview_title(pack)).text_sm())
            .child(
                Label::new(controls::game_details(pack, cx))
                    .text_sm()
                    .text_color(muted),
            )
            .child(
                Label::new(format!(
                    "{} required downloads · {} bundled files",
                    pack.required_count(),
                    pack.bundled_count()
                ))
                .text_xs()
                .text_color(muted),
            )
            .child(controls::folder_field(
                &self.folder_name,
                progress.is_some()
                    || !self.enabled
                    || pending.is_some_and(ModpackResume::is_minecraft),
                invalid_name.as_ref(),
                cx,
            ))
            .children(self.pack_destination(locked, cx))
            .when(!pack.options().is_empty(), |column| {
                column.child(self.render_modpack_options(preview, locked, cx))
            })
            .when(pack.has_restricted_downloads(), |column| {
                column.child(restricted_download_option(
                    cx,
                    preview.auto_download_restricted,
                    locked,
                    cx.listener(Self::set_automatic),
                ))
            })
            .children(manual)
            .child(self.render_modpack_actions(
                progress,
                picking,
                waiting,
                has_manual,
                invalid_name.is_none(),
                cx,
            ))
            .into_any_element()
    }

    fn pack_destination(&self, locked: bool, cx: &App) -> Option<AnyElement> {
        self.destination.has_minecraft().then(|| {
            v_flex()
                .gap_1()
                .child(Label::new(tr(cx, "instances.create.destination")).text_sm())
                .child(self.destination.render(locked || !self.enabled, cx))
                .into_any_element()
        })
    }

    fn render_modpack_options(
        &self,
        preview: &Preview,
        busy: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let offset = (preview.page - 1) * OPTIONAL_PAGE_SIZE;
        let optional = preview.pack.options();
        let pages = optional.len().div_ceil(OPTIONAL_PAGE_SIZE);
        v_flex()
            .gap_1()
            .child(
                Label::new(crate::i18n::interpolate(
                    tr(cx, "modpacks.optional"),
                    &[
                        ("selected", &preview.selected.len().to_string()),
                        ("total", &optional.len().to_string()),
                    ],
                ))
                .text_sm(),
            )
            .children(
                optional
                    .iter()
                    .skip(offset)
                    .take(OPTIONAL_PAGE_SIZE)
                    .map(|file| {
                        option_checkbox(
                            file,
                            preview.selected.contains(file.id()),
                            busy,
                            cx.listener(Self::select_modpack_option),
                        )
                    }),
            )
            .when(pages > 1 && !busy, |column| {
                column.child(
                    Pagination::new("modpack-option-pages")
                        .current_page(preview.page)
                        .total_pages(pages)
                        .on_click(cx.listener(Self::select_modpack_page)),
                )
            })
            .into_any_element()
    }

    fn render_modpack_actions(
        &self,
        progress: Option<Progress>,
        picking: bool,
        waiting: bool,
        has_manual: bool,
        valid_name: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let status = progress.map(|progress| progress.message(cx));
        h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                Button::new("cancel-modpack")
                    .label(tr(cx, "modpacks.cancel"))
                    .disabled(picking)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_or_close(window, cx))),
            )
            .child(
                Button::new("install-modpack")
                    .label(match (waiting, has_manual) {
                        (true, true) => tr(cx, "modpacks.continue"),
                        (true, false) => tr(cx, "modpacks.retry"),
                        _ => tr(cx, "modpacks.install"),
                    })
                    .primary()
                    .track_focus(&self.preview_focus)
                    .loading(progress.is_some())
                    .disabled(!self.enabled || progress.is_some() || picking || !valid_name)
                    .on_click(cx.listener(|view, _, window, cx| view.request_install(window, cx))),
            )
            .when_some(status, |row, status| {
                row.child(Label::new(status).text_sm())
            })
            .into_any_element()
    }

    fn profile_folder(&self, cx: &App) -> io::Result<()> {
        validate_folder_name(&self.folder_name.read(cx).value())
    }

    fn request_install(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.enabled
            && matches!(self.state, State::Preview(_))
            && !self.is_running(cx)
            && !self.manual_picker_open(cx)
        {
            cx.emit(ImportEvent::InstallRequested);
        }
    }

    fn select_modpack_option(
        &mut self,
        (id, checked): &(String, bool),
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let State::Preview(preview) = &mut self.state else {
            return;
        };
        if *checked {
            preview.selected.insert(id.clone());
        } else {
            preview.selected.remove(id);
        }
        cx.notify();
    }
    fn select_modpack_page(&mut self, page: &usize, _: &mut Window, cx: &mut Context<'_, Self>) {
        if let State::Preview(preview) = &mut self.state {
            preview.page = *page;
            cx.notify();
        }
    }
    fn modpack_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.keystroke.key == "escape"
            && matches!(self.state, State::Preview(_))
            && !self.is_running(cx)
        {
            cx.stop_propagation();
            self.close_modpack(window, cx);
        }
    }

    fn close_modpack(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !matches!(self.state, State::Preview(_))
            || self.is_running(cx)
            || self.manual_picker_open(cx)
        {
            return;
        }
        let attempt = self.attempt_key();
        self.state = State::Idle;
        if let Some(key) = attempt {
            self.attempts
                .update(cx, |attempts, cx| attempts.abandon(key, cx));
        }
        self.error = None;
        self.focus_modpack(window, cx);
    }
    fn cancel_or_close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(key) = self.attempt_key().filter(|_| self.is_running(cx)) {
            self.attempts.read(cx).cancel(key);
            return;
        }
        self.close_modpack(window, cx);
    }
    fn manual_picker_open(&self, cx: &App) -> bool {
        self.active_attempt(cx)
            .is_some_and(|attempt| attempt.picking(cx))
    }
    fn focus_modpack(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focus = if matches!(self.state, State::Preview(_)) {
            &self.preview_focus
        } else {
            &self.trigger
        };
        if self.focus_scope.contains_focused(window, cx) {
            focus.focus(window, cx);
        }
        cx.notify();
    }
    pub(crate) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<'_, Self>) {
        self.enabled = enabled;
        cx.notify();
    }

    pub(crate) fn set_root(&mut self, enabled: bool, unchanged: bool, cx: &mut Context<'_, Self>) {
        if !unchanged {
            self.generation = self.generation.wrapping_add(1);
            self.state = State::Idle;
            self.error = None;
            self.root_data_packs = false;
        }
        self.set_enabled(enabled, cx);
    }

    pub(crate) fn configure_roots(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.destination.configure(settings, window, cx);
        cx.notify();
    }
    fn set_automatic(&mut self, enabled: &bool, _: &mut Window, cx: &mut Context<'_, Self>) {
        if let State::Preview(preview) = &mut self.state {
            preview.auto_download_restricted = *enabled;
            cx.notify();
        }
    }
}
