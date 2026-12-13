// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The content page of one instance: its detail header, then the content tools
//! and list, with a route into Discover bound to the instance.

use axlauncher_core::desktop::{
    content::ContentClient, events::DesktopEvents, instance_model::Instance,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Button, Context, DesignIcon, Disableable, Div, Entity, IconName, IntoElement,
    Label, ListRowKind, QuietTabs, ScrollableElement, Window, detail_header_surface,
    detail_header_title, div, filled_icon_button, h_flex, list_art, list_meta, navigation_tile,
    play_button, v_flex,
};

use crate::{discover::InstanceSearch, i18n::tr};

use super::super::instances::{BrowseContent, ContentIndexDebug, loader_label};
use super::{Page, RootView};

#[path = "instance_content/pack.rs"]
mod pack;

impl RootView {
    fn open_content_project(
        &mut self,
        _: &Entity<ContentIndexDebug>,
        project: &super::super::instances::OpenContentProject,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((provider, key)) = super::super::instances::discover_project(&project.0) else {
            return;
        };
        self.navigate(Page::Discover, window, cx);
        self.discover.update(cx, |discover, cx| {
            discover.open_project(provider, key, window, cx)
        });
    }

    pub(in crate::panel) fn new_content_index(
        events: DesktopEvents,
        client: ContentClient,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<ContentIndexDebug> {
        let panel = cx.new(|cx| ContentIndexDebug::new(events, client, window, cx));
        cx.subscribe_in(&panel, window, Self::open_content_project)
            .detach();
        cx.subscribe_in(&panel, window, Self::browse_instance_content)
            .detach();
        cx.subscribe(
            &panel,
            |view, _, feedback: &super::super::instances::ContentFeedback, cx| {
                view.show_operation_success(feedback.0.clone());
                cx.notify();
            },
        )
        .detach();
        panel
    }

    /// The Content tile opens the selected instance's content page.
    pub(super) fn content_navigation_button(&self, cx: &Context<'_, Self>) -> Button {
        let selected = self.selected_instance_id();
        let page = self
            .content_instance()
            .or(selected)
            .map(Page::InstanceContent);
        match page {
            Some(page) => self.navigation_button(page, cx),
            None => idle_content_tile(cx),
        }
    }

    pub(super) fn render_instance_content(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let instance = self
            .content_instance()
            .and_then(|id| self.content_instance_entry(id));
        let Some(instance) = instance else {
            return v_flex()
                .size_full()
                .child(detail_header_surface(cx).pb_4().child(self.back_button(cx)))
                .child(
                    div()
                        .px_6()
                        .py_4()
                        .child(Label::new(tr(cx, "content-index.no-instance"))),
                )
                .into_any_element();
        };
        v_flex()
            .size_full()
            .child(self.render_detail_header(instance, cx))
            .child(
                div()
                    .id("instance-content-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(self.content_index.clone()),
            )
            .into_any_element()
    }

    fn render_detail_header(&self, entry: &Instance, cx: &mut Context<'_, Self>) -> Div {
        let count = self.content_index.read(cx).entry_count().to_string();
        let tabs = QuietTabs::folder("instance-content-tabs")
            .counted_tab(
                Some(DesignIcon::Package.into()),
                tr(cx, "instances.content"),
                count,
            )
            .selected_index(0);
        detail_header_surface(cx)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_3()
                            .child(self.back_button(cx))
                            .child(list_art(ListRowKind::Resource, cx).child(DesignIcon::Box))
                            .child(detail_header_title(
                                entry.name().to_owned(),
                                detail_meta(entry, cx),
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(self.detail_play(entry, cx))
                            .children(self.pack_actions(entry, cx)),
                    ),
            )
            .children(self.pack_update_strip(entry, cx))
            .child(tabs)
    }

    fn back_button(&self, cx: &mut Context<'_, Self>) -> axlauncher_ui::Button {
        filled_icon_button(
            "instance-content-back",
            IconName::ChevronLeft,
            tr(cx, "instances.content-back"),
            true,
            cx,
        )
        .on_click(cx.listener(|view, _, window, cx| view.navigate(Page::Instances, window, cx)))
    }

    fn detail_play(&self, entry: &Instance, cx: &mut Context<'_, Self>) -> axlauncher_ui::Button {
        let directory = entry.location().directory().to_path_buf();
        play_button(
            "instance-content-play",
            self.launch_button_disabled(entry, cx),
            cx,
        )
        .label(self.launch_button_label(&directory, "home.play", cx))
        .on_click(cx.listener(move |view, _, window, cx| view.launch(&directory, window, cx)))
    }

    /// Opens Discover bound to the page's instance when the content tools ask for it.
    pub(in crate::panel) fn browse_instance_content(
        &mut self,
        _: &Entity<ContentIndexDebug>,
        _: &BrowseContent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(entry) = self
            .content_instance()
            .and_then(|id| self.content_instance_entry(id))
        else {
            return;
        };
        let (Some(instance), Some(paths)) = (entry.content_instance(), self.paths.clone()) else {
            return;
        };
        let source = InstanceSearch::new(
            instance,
            entry.name().to_owned(),
            self.content_client.bind(paths),
        );
        let Some(source) = source else {
            return;
        };
        self.navigate(Page::Discover, window, cx);
        self.discover
            .update(cx, |view, cx| view.open_instance(source, window, cx));
    }
}

/// The loader with its build, then the game version.
fn detail_meta(entry: &Instance, cx: &App) -> Vec<Div> {
    let Some(game) = entry.game() else {
        return Vec::new();
    };
    let loader = game.loader().map(|loader| {
        let name = loader_label(loader.kind());
        let text = loader
            .build()
            .map_or_else(|| name.clone(), |build| format!("{name} {build}"));
        list_meta(Some(DesignIcon::Layers.into()), text, cx)
    });
    let version = game
        .base()
        .map(|version| list_meta(Some(DesignIcon::Box.into()), version.to_owned(), cx));
    loader
        .into_iter()
        .chain(version)
        .chain(pack::pack_meta(entry, cx))
        .collect()
}

/// The Content tile while no instance is selected: shown, but not reachable.
pub(super) fn idle_content_tile(cx: &axlauncher_ui::App) -> axlauncher_ui::Button {
    navigation_tile(
        "navigate-instance-content",
        DesignIcon::Package,
        tr(cx, "navigation.instance-content"),
        false,
        cx,
    )
    .disabled(true)
}
