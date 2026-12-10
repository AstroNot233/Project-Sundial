// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The dialog that describes the pack one instance is written to.

use std::rc::Rc;

use axlauncher_core::desktop::{
    instance_model::Instance,
    modpacks::{ModpackExportFormat, ModpackExportMetadata},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, CheckboxState, Context, DialogFooter, Div, Entity, InputState,
    NoteTone, QuietMenuItem, WeakEntity, Window, WindowExt, cart_field, cart_field_trigger,
    cart_note, open_quiet_dialog, primary_button, quiet_checkbox, quiet_dropdown, rems,
    secondary_button, text_input, v_flex,
};

use crate::i18n::tr;
use crate::modpacks::options_list::check_state;

/// Separates the groups of the export form.
const GROUP_GAP: axlauncher_ui::Rems = rems(0.75);

const FORMATS: [ModpackExportFormat; 2] = [
    ModpackExportFormat::Modrinth,
    ModpackExportFormat::CurseForge,
];

/// What one export form submits.
pub(crate) struct ExportRequest {
    pub(crate) instance: Instance,
    pub(crate) format: ModpackExportFormat,
    pub(crate) metadata: ModpackExportMetadata,
    pub(crate) include_player_data: bool,
}

type Submit = Rc<dyn Fn(ExportRequest, &mut Window, &mut App)>;

pub(crate) fn open_export(instance: Instance, submit: Submit, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| ExportForm::new(instance, window, cx));
    open_quiet_dialog(window, cx, move |dialog, window, cx| {
        let submit = submit.clone();
        let (body, footer) = form.update(cx, |form, cx| {
            (form.body(window, cx), form.footer(&submit, cx))
        });
        dialog
            .title(tr(cx, "instance-export.title"))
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

struct ExportForm {
    instance: Instance,
    name: Entity<InputState>,
    version: Entity<InputState>,
    author: Entity<InputState>,
    format: ModpackExportFormat,
    include_player_data: bool,
}

impl ExportForm {
    fn new(instance: Instance, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let name =
            cx.new(|cx| InputState::new(window, cx).default_value(instance.name().to_owned()));
        let version = cx.new(|cx| InputState::new(window, cx).default_value("1.0.0"));
        let author = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&name, |_, _, cx| cx.refresh_windows()).detach();
        cx.observe(&version, |_, _, cx| cx.refresh_windows())
            .detach();
        Self {
            instance,
            name,
            version,
            author,
            format: ModpackExportFormat::Modrinth,
            include_player_data: false,
        }
    }

    fn body(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let view = cx.entity().downgrade();
        let player_data = quiet_checkbox(
            "instance-export-player-data",
            tr(cx, "instance-export.player-data"),
            check_state(self.include_player_data),
            false,
            window,
            cx,
        )
        .on_change(move |state, _, _, cx| {
            set_player_data(&view, state == CheckboxState::Checked, cx)
        });
        v_flex()
            .id("instance-export-body")
            .gap(GROUP_GAP)
            .child(cart_note(
                tr(cx, "instance-export.hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
            .child(cart_field(
                tr(cx, "instance-export.name"),
                text_input(&self.name, false, cx).aria_label(tr(cx, "instance-export.name")),
                cx,
            ))
            .child(cart_field(
                tr(cx, "instance-export.version"),
                text_input(&self.version, false, cx).aria_label(tr(cx, "instance-export.version")),
                cx,
            ))
            .child(cart_field(
                tr(cx, "instance-export.author"),
                text_input(&self.author, false, cx).aria_label(tr(cx, "instance-export.author")),
                cx,
            ))
            .child(self.format_field(cx))
            .child(player_data)
            .into_any_element()
    }

    fn format_field(&self, cx: &Context<'_, Self>) -> Div {
        let labels = FORMATS.map(|format| (format, tr(cx, format_key(format)).to_owned()));
        let current = labels
            .iter()
            .find(|(format, _)| *format == self.format)
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
        let selected = self.format;
        let trigger = cart_field_trigger("instance-export-format", current, None, false, cx);
        let view = cx.entity().downgrade();
        let field = quiet_dropdown(trigger, Anchor::TopLeft, false, move |menu, _, _| {
            format_menu(menu, &labels, selected, &view)
        });
        cart_field(tr(cx, "instance-export.format"), field, cx)
    }

    fn footer(&self, submit: &Submit, cx: &Context<'_, Self>) -> DialogFooter {
        let disabled = self.name.read(cx).value().trim().is_empty()
            || self.version.read(cx).value().trim().is_empty();
        let submit = submit.clone();
        let confirm = primary_button("instance-export-confirm", disabled, cx)
            .label(tr(cx, "instance-export.confirm"))
            .on_click(cx.listener(move |form, _, window, cx| form.submit(&submit, window, cx)));
        let cancel = secondary_button("instance-export-cancel", false, cx)
            .label(tr(cx, "modpacks.cancel"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        DialogFooter::new().child(cancel).child(confirm)
    }

    fn submit(&self, submit: &Submit, window: &mut Window, cx: &mut App) {
        let name = self.name.read(cx).value().trim().to_owned();
        let version = self.version.read(cx).value().trim().to_owned();
        if name.is_empty() || version.is_empty() {
            return;
        }
        let author = self.author.read(cx).value().trim().to_owned();
        let request = ExportRequest {
            instance: self.instance.clone(),
            format: self.format,
            metadata: ModpackExportMetadata {
                name,
                version,
                summary: None,
                author: (!author.is_empty()).then_some(author),
            },
            include_player_data: self.include_player_data,
        };
        window.close_dialog(cx);
        submit(request, window, cx);
    }
}

fn format_menu(
    menu: axlauncher_ui::QuietMenu,
    labels: &[(ModpackExportFormat, String)],
    selected: ModpackExportFormat,
    view: &WeakEntity<ExportForm>,
) -> axlauncher_ui::QuietMenu {
    labels.iter().fold(menu, |menu, (format, label)| {
        let view = view.clone();
        let format = *format;
        menu.item(
            QuietMenuItem::new(label.clone())
                .checked(format == selected)
                .on_click(move |_, cx| choose_format(&view, format, cx)),
        )
    })
}

fn format_key(format: ModpackExportFormat) -> &'static str {
    match format {
        ModpackExportFormat::Modrinth => "instance-export.format-modrinth",
        ModpackExportFormat::CurseForge => "instance-export.format-curseforge",
    }
}

fn choose_format(view: &WeakEntity<ExportForm>, format: ModpackExportFormat, cx: &mut App) {
    change(view, cx, |form| form.format = format);
}

fn set_player_data(view: &WeakEntity<ExportForm>, enabled: bool, cx: &mut App) {
    change(view, cx, |form| form.include_player_data = enabled);
}

fn change(view: &WeakEntity<ExportForm>, cx: &mut App, update: impl FnOnce(&mut ExportForm)) {
    if let Err(error) = view.update(cx, |form, cx| {
        update(form);
        cx.refresh_windows();
    }) {
        tracing::debug!(%error, "export form input arrived after the dialog closed");
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/export.rs"]
mod tests;
