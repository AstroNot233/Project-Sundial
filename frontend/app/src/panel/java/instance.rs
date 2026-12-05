// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Java selection for an instance row.

use std::path::{Path, PathBuf};

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_core::desktop::java::JavaCatalog;
use axlauncher_ui as gpui;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, Anchor, AnyElement, App, Button, Context, ElementId, Entity, IconName,
    IntoElement, Label, QuietMenu, QuietMenuItem, RenderOnce, Sizable, WeakEntity, Window, h_flex,
    quiet_dropdown, v_flex,
};

use super::operation::preference_owner;
use super::{JavaPanel, Operation, java_feedback, java_id, runtime_title};

#[derive(IntoElement)]
pub(in crate::panel) struct InstancePicker {
    panel: Entity<JavaPanel>,
    instance: Instance,
}

impl InstancePicker {
    pub(in crate::panel) fn new(panel: Entity<JavaPanel>, entry: &Instance) -> Self {
        Self {
            panel,
            instance: entry.clone(),
        }
    }

    fn render_control(&self, panel: &JavaPanel, label: String, cx: &App) -> AnyElement {
        let Some(catalog) = panel.snapshot() else {
            return java_picker_placeholder(panel.busy(), cx);
        };
        let selected = catalog.instance_preference(&self.instance);
        let title = selection_title(&catalog, selected);
        let target = InstanceChoice {
            panel: self.panel.downgrade(),
            scope: panel.scope,
            instance: self.instance.clone(),
        };
        let id = java_id("instance-java-menu", self.instance.location().directory());
        let trigger = Button::new(id)
            .label(title)
            .accessibility_label(label)
            .icon(IconName::ChevronDown)
            .outline()
            .small()
            .when_some(selected, |trigger, path| {
                trigger.tooltip(path.display().to_string())
            });
        quiet_dropdown(trigger, Anchor::TopLeft, panel.busy(), move |menu, _, _| {
            target.menu(menu, &catalog)
        })
    }
}

impl RenderOnce for InstancePicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let panel = self.panel.read(cx);
        let label = format!("Java for {}", self.instance.name());
        v_flex()
            .id(java_id(
                "instance-java-picker",
                self.instance.location().directory(),
            ))
            .gap_1()
            .child(Label::new(label.clone()).text_sm().truncate())
            .child(h_flex().child(self.render_control(panel, label, cx)))
            .children(java_feedback(
                panel,
                Some(&preference_owner(&self.instance)),
                cx,
            ))
    }
}

fn java_picker_placeholder(busy: bool, cx: &App) -> AnyElement {
    let message = if busy {
        "Loading Java list…"
    } else {
        "Java list unavailable. Reload the launcher data to try again."
    };
    Label::new(message)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .into_any_element()
}

fn selection_title(catalog: &JavaCatalog, selected: Option<&Path>) -> String {
    let Some(selected) = selected else {
        return "Automatic".into();
    };
    catalog
        .available()
        .iter()
        .find(|runtime| runtime.path() == selected)
        .map_or_else(
            || "Automatic (saved Java unavailable)".into(),
            runtime_title,
        )
}

#[derive(Clone)]
struct InstanceChoice {
    panel: WeakEntity<JavaPanel>,
    scope: u64,
    instance: Instance,
}

impl InstanceChoice {
    fn menu(&self, menu: QuietMenu, catalog: &JavaCatalog) -> QuietMenu {
        let selected = catalog.instance_preference(&self.instance);
        let mut menu = menu
            .scrollable(true)
            .item(self.item("Automatic".into(), None, selected));
        for runtime in catalog.available() {
            let title = format!("{} · {}", runtime_title(runtime), runtime.path().display());
            menu = menu.item(self.item(title, Some(runtime.path().to_owned()), selected));
        }
        menu
    }

    fn item(&self, label: String, path: Option<PathBuf>, selected: Option<&Path>) -> QuietMenuItem {
        let checked = path.as_deref() == selected;
        let id = path.as_deref().map_or_else(
            || ElementId::Name("instance-java-automatic".into()),
            |path| java_id("instance-java-option", path),
        );
        let item = QuietMenuItem::new(label).id(id).checked(checked);
        if checked {
            return item;
        }
        let target = self.clone();
        item.on_click(move |_, cx| {
            let _ = target
                .panel
                .update(cx, |view, cx| target.select(view, path.clone(), cx));
        })
    }

    fn select(&self, view: &mut JavaPanel, path: Option<PathBuf>, cx: &mut Context<'_, JavaPanel>) {
        if self.scope != view.scope {
            return;
        }
        let operation = match self.instance.profile_id() {
            Some(profile) => Operation::Select {
                profile: profile.to_owned(),
                path,
            },
            None => Operation::SelectMinecraft {
                instance: Box::new(self.instance.clone()),
                path,
            },
        };
        view.run(operation, cx);
    }
}
