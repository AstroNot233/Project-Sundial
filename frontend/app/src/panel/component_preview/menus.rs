// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    Anchor, AnyElement, App, Button, Context, ElementId, IconName, QuietFilterItem,
    QuietFilterMenu, QuietMenu, QuietMenuItem, WeakEntity, filter_button, quiet_dropdown,
    quiet_filter_dropdown,
};

use crate::i18n::{interpolate, tr};

use super::ComponentPreview;

const SORT_FIELDS: [&str; 4] = [
    "component-preview.last-played",
    "component-preview.name",
    "component-preview.created-at",
    "component-preview.play-time",
];

const FILTER_CATEGORIES: [(&str, &str); 5] = [
    ("component-preview.filter-optimization", "1240"),
    ("component-preview.filter-graphics", "386"),
    ("component-preview.filter-tools", "902"),
    ("component-preview.filter-worlds", "211"),
    ("component-preview.filter-client", "3015"),
];

const INSTANCES: [(IconName, &str, &str); 4] = [
    (
        IconName::LayoutDashboard,
        "component-preview.instance-survival",
        "Fabric · 1.21.6",
    ),
    (
        IconName::Settings2,
        "component-preview.instance-create",
        "NeoForge · 1.21.1",
    ),
    (
        IconName::Globe,
        "component-preview.instance-vanilla",
        "Vanilla · 1.21.6",
    ),
    (
        IconName::Star,
        "component-preview.instance-quilt",
        "Quilt · 1.21.4",
    ),
];

impl ComponentPreview {
    pub(super) fn render_sort_dropdown(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        disabled: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let selected_field = self.sort_field;
        let sorted = self.descending_sort;
        let view = cx.weak_entity();
        quiet_dropdown(
            filter_button(id, icon, cx).label(label),
            Anchor::TopLeft,
            disabled,
            move |menu, _, cx| build_sort_menu(menu, selected_field, sorted, &view, cx),
        )
    }

    pub(super) fn render_filter_dropdown(
        &self,
        trigger: Button,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let selected = self.filter_categories;
        let view = cx.weak_entity();
        quiet_filter_dropdown(trigger, Anchor::TopLeft, false, move |_, cx| {
            build_filter_menu(selected, view.clone(), cx)
        })
    }

    pub(super) fn render_instance_picker(
        &self,
        trigger: Button,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let selected = self.selected_instance;
        let view = cx.weak_entity();
        quiet_dropdown(trigger, Anchor::TopLeft, false, move |menu, window, cx| {
            let menu = menu.searchable(tr(cx, "component-preview.compact-search"), window, cx);
            build_instance_menu(menu, selected, &view, cx)
        })
    }

    fn select_sort_field(&mut self, field: usize, cx: &mut Context<'_, Self>) {
        self.sort_field = field;
        cx.notify();
    }

    fn select_preview_sort(&mut self, descending: bool, cx: &mut Context<'_, Self>) {
        self.descending_sort = descending;
        cx.notify();
    }

    fn apply_filter_categories(&mut self, next: &[bool], cx: &mut Context<'_, Self>) {
        for (slot, checked) in self.filter_categories.iter_mut().zip(next.iter().copied()) {
            *slot = checked;
        }
        cx.notify();
    }

    fn select_instance(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.selected_instance = index;
        cx.notify();
    }
}

pub(super) fn render_context_menu(cx: &App) -> AnyElement {
    quiet_dropdown(
        filter_button("preview-context-menu", IconName::Ellipsis, cx)
            .label(tr(cx, "component-preview.context-menu")),
        Anchor::TopLeft,
        false,
        |menu, _, cx| {
            menu.item(QuietMenuItem::new(tr(cx, "instances.launch")).icon(IconName::Play))
                .item(QuietMenuItem::new(tr(cx, "content-index.reveal")).icon(IconName::Folder))
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.edit-instance"))
                        .icon(IconName::Settings2),
                )
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.copy-instance"))
                        .icon(IconName::Copy),
                )
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.export-modpack"))
                        .icon(IconName::FileText),
                )
                .separator()
                .item(
                    QuietMenuItem::new(tr(cx, "component-preview.delete-instance"))
                        .icon(IconName::Delete)
                        .danger(true),
                )
        },
    )
}

fn build_sort_menu(
    mut menu: QuietMenu,
    selected_field: usize,
    sorted: bool,
    view: &WeakEntity<ComponentPreview>,
    cx: &App,
) -> QuietMenu {
    menu = menu.section(tr(cx, "discover.sort.label"));
    for (index, key) in SORT_FIELDS.into_iter().enumerate() {
        menu = menu.item(sort_field_item(
            tr(cx, key),
            selected_field == index,
            index,
            view.clone(),
        ));
    }
    menu.separator()
        .section(tr(cx, "component-preview.order"))
        .item(sort_order_item(
            tr(cx, "component-preview.sort"),
            IconName::SortDescending,
            sorted,
            true,
            view.clone(),
        ))
        .item(sort_order_item(
            tr(cx, "component-preview.ascending"),
            IconName::SortAscending,
            sorted,
            false,
            view.clone(),
        ))
        .item(QuietMenuItem::new(tr(cx, "component-preview.disabled")).disabled(true))
}

fn sort_field_item(
    label: &'static str,
    checked: bool,
    index: usize,
    view: WeakEntity<ComponentPreview>,
) -> QuietMenuItem {
    QuietMenuItem::new(label)
        .checked(checked)
        .on_click(move |_, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.select_sort_field(index, cx));
            }
        })
}

fn sort_order_item(
    label: &'static str,
    icon: IconName,
    sorted: bool,
    descending: bool,
    view: WeakEntity<ComponentPreview>,
) -> QuietMenuItem {
    QuietMenuItem::new(label)
        .icon(icon)
        .checked(sorted == descending)
        .on_click(move |_, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.select_preview_sort(descending, cx));
            }
        })
}

fn build_filter_menu(
    selected: [bool; 5],
    view: WeakEntity<ComponentPreview>,
    cx: &App,
) -> QuietFilterMenu {
    let apply_template = tr(cx, "component-preview.filter-apply");
    let mut menu = QuietFilterMenu::new(
        tr(cx, "component-preview.filter-category"),
        tr(cx, "component-preview.filter-clear"),
        tr(cx, "component-preview.filter-reset"),
        move |count| {
            let count_text = count.to_string();
            interpolate(apply_template, &[("count", &count_text)]).into()
        },
    )
    .on_apply(move |next, _, cx| {
        if let Some(view) = view.upgrade() {
            view.update(cx, |view, cx| view.apply_filter_categories(next, cx));
        }
    });
    for (index, ((key, count), checked)) in FILTER_CATEGORIES.into_iter().zip(selected).enumerate()
    {
        menu = menu.item(
            QuietFilterItem::new(tr(cx, key))
                .id(ElementId::Name(
                    format!("preview-filter-item-{index}").into(),
                ))
                .count(count)
                .checked(checked),
        );
    }
    menu
}

fn build_instance_menu(
    mut menu: QuietMenu,
    selected: usize,
    view: &WeakEntity<ComponentPreview>,
    cx: &App,
) -> QuietMenu {
    for (index, (icon, label_key, subtitle)) in INSTANCES.into_iter().enumerate() {
        menu = menu.item(instance_menu_item(
            index,
            icon,
            tr(cx, label_key),
            subtitle,
            selected == index,
            view.clone(),
        ));
    }
    menu.separator().item(
        QuietMenuItem::new(tr(cx, "component-preview.new-instance"))
            .id("preview-new-instance")
            .icon(IconName::Plus)
            .pinned(true),
    )
}

fn instance_menu_item(
    index: usize,
    icon: IconName,
    label: &'static str,
    subtitle: &'static str,
    checked: bool,
    view: WeakEntity<ComponentPreview>,
) -> QuietMenuItem {
    QuietMenuItem::new(label)
        .id(ElementId::Name(format!("preview-instance-{index}").into()))
        .icon(icon)
        .subtitle(subtitle)
        .checked(checked)
        .on_click(move |_, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.select_instance(index, cx));
            }
        })
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/component_preview/menus.rs"]
mod tests;
