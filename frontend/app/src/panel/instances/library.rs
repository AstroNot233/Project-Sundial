// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Library rows and the tools shown under the selected instance.

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Context, DesignIcon, ElementId, IconName, IntoElement, ListRowKind, QuietTabs,
    card_art, card_body, card_footer, card_loader, gallery_badge, gallery_body, gallery_cover,
    h_flex, instance_card, launch_button, list_meta, list_meta_line, list_title, v_flex,
};

use crate::i18n::{language, tr};
use crate::launches::Launch;

use super::{RootView, instance_row};
use crate::panel::java::InstancePicker;

/// How the instance library lays out its instances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::panel) enum LibraryView {
    #[default]
    Details,
    Grid,
    Gallery,
}

const VIEWS: [(LibraryView, IconName, &str); 3] = [
    (
        LibraryView::Details,
        IconName::FileText,
        "instances.view-list",
    ),
    (
        LibraryView::Grid,
        IconName::LayoutDashboard,
        "instances.view-grid",
    ),
    (
        LibraryView::Gallery,
        IconName::GalleryVerticalEnd,
        "instances.view-gallery",
    ),
];

impl RootView {
    /// Chooses between the detailed list and the grid of instance cards.
    pub(super) fn render_view_switch(
        &self,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let selected = VIEWS
            .iter()
            .position(|(view, _, _)| *view == self.library_view)
            .unwrap_or_default();
        let tabs = VIEWS.into_iter().fold(
            QuietTabs::segmented("library-view"),
            |tabs, (_, icon, key)| tabs.tab(Some(icon.into()), tr(cx, key)),
        );
        tabs.selected_index(selected)
            .on_change(cx.listener(|view, index: &usize, _, cx| {
                view.library_view = VIEWS.get(*index).map_or(view.library_view, |entry| entry.0);
                cx.notify();
            }))
    }

    /// Lays out every instance as rows or cards, with the selected one's tools below.
    pub(super) fn render_library(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        if self.library_view == LibraryView::Details {
            return self.render_library_rows(cx);
        }
        let cards: Vec<_> = self
            .instances
            .entries()
            .map(|entry| self.render_card(entry, cx))
            .collect();
        let tools = self
            .instances
            .selected()
            .map(|entry| self.render_instance_tools(entry, cx).into_any_element());
        v_flex()
            .gap_3()
            .child(h_flex().flex_wrap().gap_3().children(cards))
            .children(tools)
            .into_any_element()
    }

    fn render_library_rows(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let rows: Vec<_> = self
            .instances
            .entries()
            .enumerate()
            .map(|(index, entry)| self.render_instance(index, entry, cx))
            .map(IntoElement::into_any_element)
            .collect();
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded_lg()
            .children(rows)
            .into_any_element()
    }

    fn render_card(&self, entry: &Instance, cx: &mut Context<'_, Self>) -> AnyElement {
        match self.library_view {
            LibraryView::Gallery => self.render_gallery_card(entry, cx).into_any_element(),
            LibraryView::Details | LibraryView::Grid => {
                self.render_instance_card(entry, cx).into_any_element()
            }
        }
    }

    fn render_instance_card(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let directory = entry.location().directory();
        let selected = self.instances.is_selected(directory);
        self.library_card(entry, cx)
            .child(
                card_body()
                    .child(card_art(cx).child(DesignIcon::Box))
                    .child(self.card_heading(entry, cx)),
            )
            .child(card_footer(cx).child(self.card_launch(entry, selected, cx)))
    }

    fn render_gallery_card(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.instances.is_selected(entry.location().directory());
        let cover = gallery_cover(cx).child(gallery_badge(cx).child(DesignIcon::Box));
        self.library_card(entry, cx).child(cover).child(
            gallery_body().child(self.card_heading(entry, cx)).child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .child(self.card_launch(entry, selected, cx)),
            ),
        )
    }

    /// The card shell that selects its instance when clicked.
    fn library_card(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> axlauncher_ui::Stateful<axlauncher_ui::Div> {
        let directory = entry.location().directory().to_path_buf();
        let selected = self.instances.is_selected(&directory);
        instance_card(
            ElementId::Name(format!("instance-card:{}", directory.display()).into()),
            selected,
            cx,
        )
        .on_click(cx.listener(move |view, _, _, cx| view.select_instance(directory.clone(), cx)))
    }

    fn card_launch(
        &self,
        entry: &Instance,
        selected: bool,
        cx: &mut Context<'_, Self>,
    ) -> axlauncher_ui::Button {
        let directory = entry.location().directory().to_path_buf();
        let status = self.launches.get(&directory).map(|(_, status)| status);
        let action = instance_row::launch_action(status);
        let stopping = action == instance_row::RowAction::Stop;
        let (label, disabled, icon) = if stopping {
            (
                "launch.stop",
                matches!(status, Some(Launch::Stopping)),
                IconName::Square,
            )
        } else {
            (
                "instances.launch",
                self.launch_button_disabled(entry, cx),
                IconName::Play,
            )
        };
        launch_button(
            ElementId::Name(format!("card-launch:{}", directory.display()).into()),
            selected,
            true,
            disabled,
            cx,
        )
        .icon(icon)
        .label(tr(cx, label))
        .on_click(cx.listener(move |view, _, window, cx| {
            view.handle_row_action(&directory, action, window, cx)
        }))
    }

    fn card_heading(&self, entry: &Instance, cx: &axlauncher_ui::App) -> axlauncher_ui::Div {
        let directory = entry.location().directory();
        let status = self.launches.get(directory).map(|(_, status)| status);
        card_heading(entry, cx).children(
            status
                .filter(|status| status.is_active())
                .map(|status| list_meta(None, status.message(language(cx)).into_owned(), cx)),
        )
    }

    pub(super) fn render_instance(
        &self,
        index: usize,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let directory = entry.location().directory();
        let selected = self.instances.is_selected(directory);
        let row = instance_row::row(
            entry,
            instance_row::RowState {
                index,
                selected,
                launch: self.launches.get(directory),
                has_report: self.has_crash_report(directory),
                availability: instance_row::Availability {
                    changing_folder: self.instance_folder_is_busy(directory),
                    launch_pending: self.account_selection_pending(cx)
                        || self.java_write_pending(entry, cx),
                },
            },
            cx,
            Self::row_listener(entry.location().directory().to_path_buf(), cx),
        );
        v_flex().child(row).when(selected, |instance| {
            instance.child(self.render_instance_tools(entry, cx))
        })
    }

    pub(super) fn render_instance_tools(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .gap_2()
            .px_7()
            .py_3()
            .child(InstancePicker::new(self.java.clone(), entry))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(self.instance_content_button(entry, cx))
                    .children(self.instance_memory_button(entry, cx))
                    .children(self.instance_upgrade_button(entry, cx))
                    .children(self.instance_isolation_button(entry, cx))
                    .children(self.instance_export_button(entry, cx))
                    .children(self.rename_instance_button(entry, cx))
                    .children(self.instance_folder_buttons(entry, cx)),
            )
            .children(self.render_instance_export(entry, cx))
    }
}

/// The card title above its loader and game version.
fn card_heading(entry: &Instance, cx: &axlauncher_ui::App) -> axlauncher_ui::Div {
    let kind = super::loader_kind(entry);
    v_flex()
        .gap_1()
        .child(list_title(
            ListRowKind::Instance,
            entry.name().to_owned(),
            false,
            cx,
        ))
        .child(
            list_meta_line()
                .child(card_loader(kind, super::loader_label(kind), cx))
                .children(
                    entry
                        .game()
                        .and_then(|game| game.base().map(str::to_owned))
                        .map(|version| list_meta(None, version, cx)),
                ),
        )
}
