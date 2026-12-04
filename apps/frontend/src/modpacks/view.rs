// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;
use std::io;

use axlauncher_core::desktop::modpacks::{ModpackInspectView, ModpackInstallHandle};
use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_core::state::profile::ProfileFolderName;

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AsyncWindowContext, Button, ButtonVariants, Context, Disableable,
    Entity, EventEmitter, FocusHandle, InputState, IntoElement, KeyDownEvent, Label, Pagination,
    Render, WeakEntity, Window, h_flex, v_flex,
};

use super::destination::Destination;
use crate::file_picker::choose_file;
use crate::i18n::tr;

mod controls;
mod install;
mod manual;
mod progress;
use controls::{inspect_path, option_checkbox, preview_title, restricted_download_option};
use manual::ManualDownloads;
use progress::Progress;

pub(crate) enum ImportEvent {
    InstallRequested,
}

impl EventEmitter<ImportEvent> for ModpackImport {}

const OPTIONAL_PAGE_SIZE: usize = 10;

pub(crate) struct ModpackImport {
    focus_scope: FocusHandle,
    trigger: FocusHandle,
    preview_focus: FocusHandle,
    folder_name: Entity<InputState>,
    destination: Destination,
    state: State,
    error: Option<String>,
    root_data_packs: bool,
    enabled: bool,
}

enum State {
    Idle,
    Inspecting,
    Preview(Preview),
    Installing(Preview, Progress, ModpackInstallHandle),
}

struct Preview {
    pack: ModpackInspectView,
    selected: BTreeSet<String>,
    auto_download_restricted: bool,
    manual: Entity<ManualDownloads>,
    pending: Option<Box<ModpackInstallHandle>>,
    page: usize,
}

impl Preview {
    fn new(pack: ModpackInspectView, cx: &mut App) -> Self {
        Self {
            pack,
            selected: BTreeSet::new(),
            auto_download_restricted: true,
            manual: cx.new(|_| ManualDownloads::default()),
            pending: None,
            page: 1,
        }
    }
}

impl ModpackImport {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let folder_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Enter a folder name"));
        cx.observe(&folder_name, |_, _, cx| cx.notify()).detach();
        Self {
            focus_scope: cx.focus_handle(),
            trigger: cx.focus_handle(),
            preview_focus: cx.focus_handle(),
            folder_name,
            destination: Destination::new(window, cx),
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
                    State::Preview(preview) => Some((preview, None)),
                    State::Installing(preview, progress, _) => Some((preview, Some(*progress))),
                    _ => None,
                },
                |column, (preview, progress)| {
                    column.child(self.render_modpack_preview(preview, progress, cx))
                },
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
    fn render_modpack_preview(
        &self,
        preview: &Preview,
        progress: Option<Progress>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let pack = &preview.pack;
        let waiting = preview.pending.is_some();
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
                    || preview
                        .pending
                        .as_ref()
                        .is_some_and(|install| install.is_minecraft()),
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
            .when(
                progress.is_none() && preview.manual.read(cx).has_pending(),
                |column| column.child(preview.manual.clone()),
            )
            .child(self.render_modpack_actions(
                progress,
                preview.manual.read(cx).picking(),
                waiting,
                preview.manual.read(cx).has_pending(),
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
                    .ghost()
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

    fn profile_folder(&self, cx: &App) -> io::Result<ProfileFolderName> {
        ProfileFolderName::new(&self.folder_name.read(cx).value())
    }

    fn request_install(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.enabled && matches!(self.state, State::Preview(_)) && !self.manual_picker_open(cx) {
            cx.emit(ImportEvent::InstallRequested);
        }
    }

    fn choose_modpack(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !matches!(self.state, State::Idle) || !self.enabled {
            return;
        }
        self.state = State::Inspecting;
        self.error = None;
        self.root_data_packs = false;
        let selection = choose_file(tr(cx, "modpacks.choose-archive"), cx);
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |view, cx| {
            let result = inspect_path(selection.await, executor).await;
            complete_preview(view, cx, result);
        })
        .detach();
        cx.notify();
    }

    fn finish_modpack_preview(
        &mut self,
        result: Result<Option<ModpackInspectView>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let pack = match result {
            Ok(Some(pack)) => pack,
            other => {
                self.error = other.err();
                self.state = State::Idle;
                self.focus_modpack(window, cx);
                return;
            }
        };
        self.folder_name.update(cx, |input, cx| {
            input.set_value(pack.name().to_owned(), window, cx)
        });
        self.state = State::Preview(Preview::new(pack, cx));
        self.focus_modpack(window, cx);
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
        if event.keystroke.key == "escape" && matches!(self.state, State::Preview(_)) {
            cx.stop_propagation();
            self.close_modpack(window, cx);
        }
    }

    fn close_modpack(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !matches!(self.state, State::Preview(_)) || self.manual_picker_open(cx) {
            return;
        }
        self.state = State::Idle;
        self.error = None;
        self.focus_modpack(window, cx);
    }
    fn cancel_or_close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let State::Installing(_, _, handle) = &self.state {
            handle.cancel();
            return;
        }
        self.close_modpack(window, cx);
    }
    fn manual_picker_open(&self, cx: &App) -> bool {
        matches!(&self.state, State::Preview(preview) if preview.manual.read(cx).picking())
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

fn complete_preview(
    view: WeakEntity<ModpackImport>,
    cx: &mut AsyncWindowContext,
    result: Result<Option<ModpackInspectView>, String>,
) {
    let _ = view.update_in(cx, |view, window, cx| {
        view.finish_modpack_preview(result, window, cx)
    });
}
