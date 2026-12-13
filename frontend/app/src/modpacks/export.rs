// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The three-step dialog that turns one instance into a modpack archive.
//!
//! Opening it refreshes the instance's content once and then reads a snapshot
//! from the local content index. The user chooses categories, adjusts single
//! files and names the pack before choosing where to save it.

use std::rc::Rc;

use axlauncher_core::desktop::{
    content::DesktopContent,
    data::DataRoot,
    events::DesktopEvents,
    instance_model::Instance,
    modpacks::{ModpackClient, ModpackExportFormat, ModpackExportMetadata},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Button, CheckboxState, ClickEvent, Context, DialogFooter, Entity, InputState,
    Pixels, Task, Window, WindowExt, div, open_quiet_dialog, primary_button, px, secondary_button,
};

use crate::i18n::{interpolate, tr};

mod categories;
mod files;
mod load;
mod package;
mod selection;

use load::{Load, RefreshNotice};
use selection::ExportDraft;

/// Fits the file listing and its sizes beside each other.
const DIALOG_WIDTH: Pixels = px(720.);
/// Keeps the footer on screen while a long listing scrolls.
const BODY_HEIGHT: Pixels = px(440.);
const STEP_COUNT: usize = 3;

/// The services one export dialog reads from.
#[derive(Clone)]
pub(crate) struct ExportServices {
    pub(crate) content: DesktopContent,
    pub(crate) modpacks: ModpackClient,
    pub(crate) events: DesktopEvents,
    pub(crate) data: DataRoot,
}

/// What one completed dialog submits.
pub(crate) struct ExportRequest {
    pub(crate) instance: Instance,
    pub(crate) format: ModpackExportFormat,
    pub(crate) metadata: ModpackExportMetadata,
    pub(crate) files: Vec<String>,
}

type Submit = Rc<dyn Fn(ExportRequest, &mut Window, &mut App)>;

/// Opens the dialog. `requirements` names the game and loader the manifest records.
pub(crate) fn open_export(
    instance: Instance,
    requirements: String,
    services: ExportServices,
    submit: Submit,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| {
        let mut dialog = ExportDialog::idle(instance, requirements, services, window, cx);
        dialog.start_load(cx);
        dialog
    });
    present(dialog, submit, window, cx);
}

/// Shows one dialog entity, drawing its current step on every frame.
fn present(dialog: Entity<ExportDialog>, submit: Submit, window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, move |modal, window, cx| {
        let (title, body, footer) = dialog.update(cx, |dialog, cx| {
            (
                dialog.title(cx),
                dialog.body(window, cx),
                dialog.footer(&submit, cx),
            )
        });
        modal
            .width(DIALOG_WIDTH)
            .title(title)
            .child(body)
            .footer(footer)
    });
}

/// The archive name a chosen format suggests.
pub(crate) fn suggested_name(
    metadata: &ModpackExportMetadata,
    format: ModpackExportFormat,
) -> String {
    let extension = match format {
        ModpackExportFormat::Modrinth => "mrpack",
        ModpackExportFormat::CurseForge => "zip",
    };
    format!(
        "{}-{}.{extension}",
        file_stem(&metadata.name),
        file_stem(&metadata.version)
    )
}

fn file_stem(value: &str) -> String {
    let replaced: String = value
        .trim()
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            character if character.is_control() => '-',
            character => character,
        })
        .collect();
    let trimmed = replaced.trim_matches(['.', ' ']).to_owned();
    if trimmed.is_empty() {
        "pack".to_owned()
    } else {
        trimmed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Categories,
    Files,
    Package,
}

impl Step {
    fn number(self) -> usize {
        match self {
            Self::Categories => 1,
            Self::Files => 2,
            Self::Package => 3,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Categories => "instance-export.step-categories",
            Self::Files => "instance-export.step-files",
            Self::Package => "instance-export.step-package",
        }
    }
}

struct ExportDialog {
    instance: Instance,
    requirements: String,
    services: ExportServices,
    step: Step,
    load: Load,
    refresh_notice: Option<RefreshNotice>,
    draft: ExportDraft,
    folder: String,
    search: Entity<InputState>,
    selected_only: bool,
    package: package::PackageForm,
    _loading: Option<Task<()>>,
}

impl ExportDialog {
    /// A dialog on its first step that has not started loading.
    fn idle(
        instance: Instance,
        requirements: String,
        services: ExportServices,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&search, |_, _, cx| cx.refresh_windows())
            .detach();
        let package = package::PackageForm::new(instance.name(), window, cx);
        Self {
            instance,
            requirements,
            services,
            step: Step::Categories,
            load: Load::default(),
            refresh_notice: None,
            draft: ExportDraft::default(),
            folder: String::new(),
            search,
            selected_only: false,
            package,
            _loading: None,
        }
    }

    fn title(&self, cx: &App) -> String {
        let current = self.step.number().to_string();
        let total = STEP_COUNT.to_string();
        interpolate(
            tr(cx, "instance-export.step"),
            &[
                ("current", &current),
                ("total", &total),
                ("name", tr(cx, self.step.key())),
            ],
        )
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let content = match (&self.load, self.step) {
            (Load::Ready(snapshot), Step::Categories) => {
                self.categories_step(&snapshot.clone(), window, cx)
            }
            (Load::Ready(snapshot), Step::Files) => self.files_step(&snapshot.clone(), window, cx),
            (Load::Ready(snapshot), Step::Package) => self.package_step(&snapshot.clone(), cx),
            _ => self.loading_view(cx),
        };
        div()
            .id("instance-export-body")
            .h(BODY_HEIGHT)
            .overflow_y_scroll()
            .child(content)
            .into_any_element()
    }

    fn footer(&self, submit: &Submit, cx: &Context<'_, Self>) -> DialogFooter {
        let back = match self.step {
            Step::Categories => secondary_button("instance-export-cancel", false, cx)
                .label(tr(cx, "modpacks.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx)),
            _ => secondary_button("instance-export-back", false, cx)
                .label(tr(cx, "instance-export.back"))
                .on_click(cx.listener(|dialog, _, _, cx| dialog.go_back(cx))),
        };
        let forward = match self.step {
            Step::Package => self.confirm_button(submit.clone(), cx),
            _ => primary_button("instance-export-next", !self.load.is_ready(), cx)
                .label(tr(cx, "instance-export.next"))
                .on_click(cx.listener(|dialog, _, _, cx| dialog.go_forward(cx))),
        };
        DialogFooter::new().child(back).child(forward)
    }

    fn confirm_button(&self, submit: Submit, cx: &Context<'_, Self>) -> Button {
        primary_button("instance-export-confirm", !self.can_submit(cx), cx)
            .label(tr(cx, "instance-export.confirm"))
            .on_click(cx.listener(move |dialog, _, window, cx| dialog.submit(&submit, window, cx)))
    }

    fn go_back(&mut self, cx: &mut Context<'_, Self>) {
        self.step = match self.step {
            Step::Package => Step::Files,
            Step::Files | Step::Categories => Step::Categories,
        };
        Self::changed(cx);
    }

    fn go_forward(&mut self, cx: &mut Context<'_, Self>) {
        if !self.load.is_ready() {
            return;
        }
        self.step = match self.step {
            Step::Categories => Step::Files,
            Step::Files | Step::Package => Step::Package,
        };
        Self::changed(cx);
    }

    fn selected_paths(&self) -> Vec<String> {
        match &self.load {
            Load::Ready(snapshot) => self.draft.selected_paths(&snapshot.files),
            _ => Vec::new(),
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        self.package.is_complete(cx) && !self.selected_paths().is_empty()
    }

    fn submit(&self, submit: &Submit, window: &mut Window, cx: &mut App) {
        if !self.can_submit(cx) {
            return;
        }
        let request = ExportRequest {
            instance: self.instance.clone(),
            format: self.package.format,
            metadata: self.package.metadata(cx),
            files: self.selected_paths(),
        };
        window.close_dialog(cx);
        submit(request, window, cx);
    }

    /// Re-renders the dialog, which is drawn from outside this entity.
    fn changed(cx: &mut Context<'_, Self>) {
        cx.notify();
        cx.refresh_windows();
    }

    fn checkbox_listener(
        cx: &Context<'_, Self>,
        apply: impl Fn(&mut Self, bool) + 'static,
    ) -> impl Fn(CheckboxState, &ClickEvent, &mut Window, &mut App) + 'static {
        let listener = cx.listener(move |dialog, state: &CheckboxState, _, cx| {
            apply(dialog, *state == CheckboxState::Checked);
            Self::changed(cx);
        });
        move |state, _, window, cx| listener(&state, window, cx)
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/export.rs"]
mod tests;
