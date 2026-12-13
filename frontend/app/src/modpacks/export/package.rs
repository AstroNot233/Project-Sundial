// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The third step: name the pack and choose its format.

use axlauncher_core::desktop::modpacks::{
    ModpackExportFormat, ModpackExportMetadata, ModpackExportSnapshot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, Context, Div, Entity, InputState, NoteTone, QuietMenu, QuietMenuItem,
    WeakEntity, Window, cart_field, cart_field_trigger, cart_note, quiet_dropdown, rems,
    text_input, v_flex,
};

use super::ExportDialog;
use crate::i18n::{interpolate, tr};

/// Separates the groups of the package form.
const GROUP_GAP: axlauncher_ui::Rems = rems(0.75);

const FORMATS: [ModpackExportFormat; 2] = [
    ModpackExportFormat::Modrinth,
    ModpackExportFormat::CurseForge,
];

/// The metadata fields and archive format of the written pack.
pub(super) struct PackageForm {
    pub(super) name: Entity<InputState>,
    version: Entity<InputState>,
    author: Entity<InputState>,
    summary: Entity<InputState>,
    pub(super) format: ModpackExportFormat,
}

impl PackageForm {
    pub(super) fn new<T: 'static>(
        name: &str,
        window: &mut Window,
        cx: &mut Context<'_, T>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        let version = cx.new(|cx| InputState::new(window, cx).default_value("1.0.0"));
        let author = cx.new(|cx| InputState::new(window, cx));
        let summary = cx.new(|cx| InputState::new(window, cx));
        for input in [&name, &version] {
            cx.observe(input, |_, _, cx| cx.refresh_windows()).detach();
        }
        Self {
            name,
            version,
            author,
            summary,
            format: ModpackExportFormat::Modrinth,
        }
    }

    pub(super) fn is_complete(&self, cx: &App) -> bool {
        !self.name.read(cx).value().trim().is_empty()
            && !self.version.read(cx).value().trim().is_empty()
    }

    pub(super) fn metadata(&self, cx: &App) -> ModpackExportMetadata {
        let optional = |input: &Entity<InputState>| {
            let value = input.read(cx).value().trim().to_owned();
            (!value.is_empty()).then_some(value)
        };
        ModpackExportMetadata {
            name: self.name.read(cx).value().trim().to_owned(),
            version: self.version.read(cx).value().trim().to_owned(),
            summary: optional(&self.summary),
            author: optional(&self.author),
        }
    }
}

impl ExportDialog {
    pub(super) fn package_step(
        &mut self,
        snapshot: &ModpackExportSnapshot,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let form = &self.package;
        let field = |key: &'static str, input: &Entity<InputState>, cx: &App| {
            cart_field(
                tr(cx, key),
                text_input(input, false, cx).aria_label(tr(cx, key)),
                cx,
            )
        };
        v_flex()
            .gap(GROUP_GAP)
            .child(self.selection_summary(snapshot, cx))
            .child(self.source_summary(snapshot, cx))
            .children(self.package_notes(snapshot, cx))
            .child(field("instance-export.name", &form.name, cx))
            .child(field("instance-export.version", &form.version, cx))
            .child(field("instance-export.author", &form.author, cx))
            .child(field("instance-export.summary", &form.summary, cx))
            .child(self.format_field(cx))
            .child(cart_note(
                tr(cx, "instance-export.format-hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
            .into_any_element()
    }

    /// How many selected files the chosen format can reference instead of storing.
    fn source_summary(&self, snapshot: &ModpackExportSnapshot, cx: &Context<'_, Self>) -> Div {
        let selected = snapshot
            .files
            .iter()
            .filter(|file| self.draft.contains(file));
        let (referenced, bundled) =
            selected.fold((0usize, 0usize), |(referenced, bundled), file| {
                let known = match self.package.format {
                    ModpackExportFormat::Modrinth => file.sources.modrinth,
                    ModpackExportFormat::CurseForge => file.sources.curseforge,
                };
                (
                    referenced + usize::from(known),
                    bundled + usize::from(!known),
                )
            });
        let catalog = match self.package.format {
            ModpackExportFormat::Modrinth => "Modrinth",
            ModpackExportFormat::CurseForge => "CurseForge",
        };
        let text = interpolate(
            tr(cx, "instance-export.sources"),
            &[
                ("referenced", &referenced.to_string()),
                ("catalog", catalog),
                ("bundled", &bundled.to_string()),
            ],
        );
        cart_note(text, NoteTone::Accent, None, cx)
    }

    fn package_notes(&self, snapshot: &ModpackExportSnapshot, cx: &Context<'_, Self>) -> Vec<Div> {
        self.refresh_notice
            .as_ref()
            .and_then(|notice| notice.text(self.package.format, cx))
            .into_iter()
            .chain(snapshot.warnings.iter().cloned())
            .map(|note| cart_note(note, NoteTone::Danger, None, cx))
            .collect()
    }

    fn format_field(&self, cx: &Context<'_, Self>) -> Div {
        let labels = FORMATS.map(|format| (format, tr(cx, format_key(format)).to_owned()));
        let current = labels
            .iter()
            .find(|(format, _)| *format == self.package.format)
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
        let selected = self.package.format;
        let trigger = cart_field_trigger("instance-export-format", current, None, false, cx);
        let view = cx.entity().downgrade();
        let field = quiet_dropdown(trigger, Anchor::TopLeft, false, move |menu, _, _| {
            Self::format_menu(menu, &labels, selected, &view)
        });
        cart_field(tr(cx, "instance-export.format"), field, cx)
    }

    fn format_menu(
        menu: QuietMenu,
        labels: &[(ModpackExportFormat, String)],
        selected: ModpackExportFormat,
        view: &WeakEntity<Self>,
    ) -> QuietMenu {
        labels.iter().fold(menu, |menu, (format, label)| {
            let view = view.clone();
            let format = *format;
            menu.item(
                QuietMenuItem::new(label.clone())
                    .checked(format == selected)
                    .on_click(move |_, cx| Self::select_format(&view, format, cx)),
            )
        })
    }

    fn select_format(view: &WeakEntity<Self>, format: ModpackExportFormat, cx: &mut App) {
        if let Err(error) = view.update(cx, |dialog, cx| {
            dialog.package.format = format;
            Self::changed(cx);
        }) {
            tracing::debug!(%error, "export format selected after the dialog closed");
        }
    }
}

fn format_key(format: ModpackExportFormat) -> &'static str {
    match format {
        ModpackExportFormat::Modrinth => "instance-export.format-modrinth",
        ModpackExportFormat::CurseForge => "instance-export.format-curseforge",
    }
}
