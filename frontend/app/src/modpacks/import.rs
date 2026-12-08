// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, rc::Rc};

use axlauncher_core::desktop::{
    instance_model::InstanceRoot,
    instance_settings::validate_folder_name,
    modpacks::{ModpackInspectView, ModpackOptionView},
    settings::MinecraftRoot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, AppContext, Context, DesignIcon, DialogFooter, Div, Entity, Icon,
    IconName, InputState, NoteTone, QuietMenuItem, WeakEntity, Window, WindowExt, cart_field,
    cart_field_trigger, cart_instance_meta, cart_note, cart_pack_summary, open_quiet_dialog,
    primary_button, px, quiet_checkbox, quiet_dropdown, secondary_button, text_input, v_flex,
};

use crate::{
    discover::suggest_folder,
    i18n::{interpolate, tr},
};

use super::options_list::{ToggleOption, check_state, option_rows, options_header};

/// Maximum height of the local import form before it scrolls.
const FORM_HEIGHT: axlauncher_ui::Pixels = px(520.);
/// Long lists of optional files scroll within the form.
const OPTION_HEIGHT: axlauncher_ui::Pixels = px(240.);
/// Separates the groups of the import form.
const GROUP_GAP: axlauncher_ui::Pixels = px(12.);

pub(crate) struct ImportRequest {
    pub(crate) folder: String,
    pub(crate) pack: ModpackInspectView,
    pub(crate) options: BTreeSet<String>,
    pub(crate) automatic: bool,
    pub(crate) destination: Option<MinecraftRoot>,
}

type Submit = Rc<dyn Fn(ImportRequest, &mut Window, &mut App)>;

pub(crate) fn open_import(
    pack: ModpackInspectView,
    roots: Vec<MinecraftRoot>,
    folders: Vec<(InstanceRoot, BTreeSet<String>)>,
    submit: Submit,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| ImportForm::new(pack, roots, folders, window, cx));
    open_quiet_dialog(window, cx, move |dialog, window, cx| {
        let submit = submit.clone();
        let (body, footer) = form.update(cx, |form, cx| {
            (form.body(window, cx), form.footer(submit, cx))
        });
        dialog
            .title(tr(cx, "modpack-import.title"))
            .child(body)
            .footer(footer)
    });
}

struct ImportForm {
    pack: ModpackInspectView,
    name: Entity<InputState>,
    roots: Vec<MinecraftRoot>,
    folders: Vec<(InstanceRoot, BTreeSet<String>)>,
    destination: Option<MinecraftRoot>,
    available: Vec<ModpackOptionView>,
    selected: BTreeSet<String>,
    automatic: bool,
}

impl ImportForm {
    fn new(
        pack: ModpackInspectView,
        roots: Vec<MinecraftRoot>,
        folders: Vec<(InstanceRoot, BTreeSet<String>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let suggested = folders
            .iter()
            .find_map(|(root, items)| (*root == InstanceRoot::Workspace).then_some(items))
            .map_or_else(
                || pack.name().to_owned(),
                |taken| suggest_folder(pack.name(), taken),
            );
        let name = cx.new(|cx| InputState::new(window, cx).default_value(suggested));
        cx.observe(&name, |_, _, cx| cx.refresh_windows()).detach();
        let available = pack.options();
        Self {
            pack,
            name,
            roots,
            folders,
            destination: None,
            available,
            selected: BTreeSet::new(),
            automatic: true,
        }
    }

    fn folder(&self, cx: &App) -> Result<String, String> {
        let value = self.name.read(cx).value();
        let name = value.trim();
        if name.is_empty() {
            return Err(tr(cx, "modpack-panel.folder-empty").into());
        }
        validate_folder_name(name).map_err(|error| error.to_string())?;
        let root = self
            .destination
            .clone()
            .map_or(InstanceRoot::Workspace, InstanceRoot::Minecraft);
        let taken = self
            .folders
            .iter()
            .find_map(|(entry, items)| (*entry == root).then_some(items));
        if let Some(taken) = taken.filter(|items| items.contains(&name.to_lowercase())) {
            return Err(interpolate(
                tr(cx, "modpack-panel.folder-taken"),
                &[("suggestion", &suggest_folder(name, taken))],
            ));
        }
        Ok(name.to_owned())
    }

    fn body(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let summary = self.summary(cx);
        let source = interpolate(
            tr(cx, "modpack-import.source"),
            &[
                ("source", self.pack.source_label()),
                ("version", self.pack.version()),
            ],
        );
        let note = self.folder(cx).map_or_else(
            |error| {
                cart_note(
                    error,
                    NoteTone::Danger,
                    Some(Icon::new(IconName::TriangleAlert)),
                    cx,
                )
            },
            |folder| {
                cart_note(
                    interpolate(
                        tr(cx, "modpack-panel.folder-preview"),
                        &[("folder", &folder)],
                    ),
                    NoteTone::Muted,
                    None,
                    cx,
                )
            },
        );
        let optional = self.options(window, cx);
        let restricted = self.restricted(window, cx);
        v_flex()
            .id("modpack-import-body")
            .gap(GROUP_GAP)
            .max_h(FORM_HEIGHT)
            .overflow_y_scroll()
            .child(summary)
            .child(cart_note(source, NoteTone::Muted, None, cx))
            .child(cart_field(
                tr(cx, "modpacks.folder-name"),
                text_input(&self.name, false, cx).aria_label(tr(cx, "modpacks.folder-name")),
                cx,
            ))
            .child(note)
            .children(self.destination(cx))
            .children(optional)
            .children(restricted)
            .child(cart_note(
                tr(cx, "modpack-import.link-note"),
                NoteTone::Muted,
                Some(Icon::new(DesignIcon::Link)),
                cx,
            ))
            .into_any_element()
    }

    fn summary(&self, cx: &App) -> Div {
        let (loader, _) = self.pack.loader().unwrap_or_default();
        let meta = cart_instance_meta(
            loader,
            loader.to_owned(),
            self.pack.minecraft_version().to_owned(),
            cx,
        );
        cart_pack_summary(
            Icon::new(DesignIcon::Package),
            self.pack.name().to_owned(),
            meta,
            None,
            cx,
        )
    }

    fn options(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<Div> {
        if self.available.is_empty() {
            return None;
        }
        let view = cx.entity().downgrade();
        let all = options_header(
            self.selected.len(),
            self.available.len(),
            move |checked, _, cx| select_all(&view, checked, cx),
            window,
            cx,
        );
        let view = cx.entity().downgrade();
        let toggle: ToggleOption = Rc::new(move |id, checked, _, cx| {
            change(&view, cx, |form| set_option(form, id, checked))
        });
        let rows = option_rows(&self.available, &self.selected, false, toggle, window, cx);
        Some(
            v_flex().gap_2().child(all).child(
                v_flex()
                    .id("modpack-import-options")
                    .max_h(OPTION_HEIGHT)
                    .overflow_y_scroll()
                    .children(rows),
            ),
        )
    }

    fn restricted(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        if !self.pack.has_restricted_downloads() {
            return None;
        }
        let view = cx.entity().downgrade();
        Some(
            quiet_checkbox(
                "modpack-import-restricted",
                tr(cx, "modpacks.automatic-restricted"),
                check_state(self.automatic),
                false,
                window,
                cx,
            )
            .on_change(move |state, _, _, cx| {
                set_automatic(&view, state == axlauncher_ui::CheckboxState::Checked, cx)
            })
            .into_any_element(),
        )
    }

    fn destination(&self, cx: &Context<'_, Self>) -> Option<Div> {
        if self.roots.is_empty() {
            return None;
        }
        let workspace = tr(cx, "settings.workspace.label");
        let label = self.destination.as_ref().map_or_else(
            || workspace.to_owned(),
            |root| root.path().display().to_string(),
        );
        let selected = self.destination.clone();
        let choices = std::iter::once((workspace.to_owned(), None))
            .chain(
                self.roots
                    .iter()
                    .cloned()
                    .map(|root| (root.path().display().to_string(), Some(root))),
            )
            .collect::<Vec<_>>();
        let trigger = cart_field_trigger("modpack-import-destination", label, None, false, cx);
        let view = cx.entity().downgrade();
        let field = quiet_dropdown(trigger, Anchor::TopLeft, false, move |menu, _, _| {
            destination_menu(menu, &choices, selected.as_ref(), &view)
        });
        Some(cart_field(
            tr(cx, "instances.create.destination"),
            field,
            cx,
        ))
    }

    fn footer(&self, submit: Submit, cx: &Context<'_, Self>) -> DialogFooter {
        let confirm = primary_button("modpack-import-install", self.folder(cx).is_err(), cx)
            .label(tr(cx, "modpacks.install"))
            .on_click(cx.listener(move |form, _, window, cx| form.submit(&submit, window, cx)));
        let cancel = secondary_button("modpack-import-cancel", false, cx)
            .label(tr(cx, "modpacks.cancel"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        DialogFooter::new().child(cancel).child(confirm)
    }

    fn submit(&self, submit: &Submit, window: &mut Window, cx: &mut App) {
        let Ok(folder) = self.folder(cx) else {
            return;
        };
        let request = ImportRequest {
            folder,
            pack: self.pack.clone(),
            options: self.selected.clone(),
            automatic: self.automatic,
            destination: self.destination.clone(),
        };
        window.close_dialog(cx);
        submit(request, window, cx);
    }
}

fn destination_menu(
    mut menu: axlauncher_ui::QuietMenu,
    choices: &[(String, Option<MinecraftRoot>)],
    selected: Option<&MinecraftRoot>,
    view: &WeakEntity<ImportForm>,
) -> axlauncher_ui::QuietMenu {
    for (label, destination) in choices {
        let checked = destination.as_ref() == selected;
        let destination = destination.clone();
        let view = view.clone();
        menu = menu.item(
            QuietMenuItem::new(label.clone())
                .checked(checked)
                .on_click(move |_, cx| choose_destination(&view, destination.clone(), cx)),
        );
    }
    menu
}

fn choose_destination(
    form: &WeakEntity<ImportForm>,
    destination: Option<MinecraftRoot>,
    cx: &mut App,
) {
    change(form, cx, |form| form.destination = destination);
}

fn set_option(form: &mut ImportForm, id: &str, checked: bool) {
    if checked {
        form.selected.insert(id.to_owned());
    } else {
        form.selected.remove(id);
    }
}

fn set_automatic(form: &WeakEntity<ImportForm>, checked: bool, cx: &mut App) {
    change(form, cx, |form| form.automatic = checked);
}

fn select_all(form: &WeakEntity<ImportForm>, checked: bool, cx: &mut App) {
    change(form, cx, |form| {
        form.selected = if checked {
            form.available
                .iter()
                .map(|option| option.id().to_owned())
                .collect()
        } else {
            BTreeSet::new()
        };
    });
}

fn change(form: &WeakEntity<ImportForm>, cx: &mut App, update: impl FnOnce(&mut ImportForm)) {
    if let Err(error) = form.update(cx, |form, cx| {
        update(form);
        cx.refresh_windows();
    }) {
        tracing::debug!(%error, "modpack import input arrived after the dialog closed");
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/import.rs"]
mod tests;
