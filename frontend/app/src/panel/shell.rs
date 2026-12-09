// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The navigation sidebar and scrollable page layout.

use axlauncher_core::desktop::{
    content::ContentClient, events::DesktopEvents, instance_model::InstanceId,
};
#[cfg(feature = "dev-tools")]
use axlauncher_ui::GroupBox;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Button, Context, DesignIcon, Disableable, ElementId, Entity, Icon,
    IconName, IntoElement, Label, Render, ScrollableElement, Sizable, StyledExt, Window, div,
    h_flex, navigation_rail, navigation_tile, shell_title_bar, v_flex,
};

use crate::i18n::tr;

use super::RootView;

mod instance_content;

/// Corner where the page surface meets the title bar and navigation rail.
const PAGE_RADIUS: axlauncher_ui::Pixels = axlauncher_ui::px(10.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Home,
    Instances,
    InstanceContent(InstanceId),
    Discover,
    Downloads,
    Settings,
    #[cfg(feature = "dev-tools")]
    Debug,
    #[cfg(feature = "dev-tools")]
    ComponentPreview,
}

impl Page {
    fn label(self, cx: &axlauncher_ui::App) -> &'static str {
        match self {
            Self::Home => tr(cx, "navigation.home"),
            Self::Instances => tr(cx, "navigation.instances"),
            Self::InstanceContent(_) => tr(cx, "navigation.instance-content"),
            Self::Discover => tr(cx, "navigation.discover"),
            Self::Downloads => tr(cx, "navigation.downloads"),
            Self::Settings => tr(cx, "navigation.settings"),
            #[cfg(feature = "dev-tools")]
            Self::Debug => tr(cx, "navigation.debug"),
            #[cfg(feature = "dev-tools")]
            Self::ComponentPreview => tr(cx, "navigation.component-preview"),
        }
    }

    fn navigation_id(self) -> &'static str {
        match self {
            Self::Home => "navigate-home",
            Self::Instances => "navigate-instances",
            Self::InstanceContent(_) => "navigate-instance-content",
            Self::Discover => "navigate-discover",
            Self::Downloads => "navigate-downloads",
            Self::Settings => "navigate-settings",
            #[cfg(feature = "dev-tools")]
            Self::Debug => "navigate-debug",
            #[cfg(feature = "dev-tools")]
            Self::ComponentPreview => "navigate-component-preview",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Home => DesignIcon::House.into(),
            Self::Instances => DesignIcon::LibraryBig.into(),
            Self::InstanceContent(_) => DesignIcon::Package.into(),
            Self::Discover => DesignIcon::Compass.into(),
            Self::Downloads => DesignIcon::Download.into(),
            Self::Settings => IconName::Settings.into(),
            #[cfg(feature = "dev-tools")]
            Self::Debug => IconName::SquareTerminal.into(),
            #[cfg(feature = "dev-tools")]
            Self::ComponentPreview => IconName::Palette.into(),
        }
    }
}

impl RootView {
    fn open_content_project(
        &mut self,
        _: &Entity<super::instances::ContentIndexDebug>,
        project: &super::instances::OpenContentProject,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((provider, key)) = super::instances::discover_project(&project.0) else {
            return;
        };
        self.navigate(Page::Discover, window, cx);
        self.discover.update(cx, |discover, cx| {
            discover.open_project(provider, key, window, cx)
        });
    }

    pub(super) fn new_content_index(
        events: DesktopEvents,
        client: ContentClient,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<super::instances::ContentIndexDebug> {
        let panel =
            cx.new(|cx| super::instances::ContentIndexDebug::new(events, client, window, cx));
        cx.subscribe_in(&panel, window, Self::open_content_project)
            .detach();
        cx.subscribe_in(&panel, window, Self::browse_instance_content)
            .detach();
        cx.subscribe(
            &panel,
            |view, _, feedback: &super::instances::ContentFeedback, cx| {
                view.show_operation_success(feedback.0.clone());
                cx.notify();
            },
        )
        .detach();
        panel
    }

    fn render_sidebar(&self, cx: &Context<'_, Self>) -> AnyElement {
        let primary = [
            self.navigation_button(Page::Home, cx),
            self.navigation_button(Page::Discover, cx),
            self.navigation_button(Page::Instances, cx),
            self.content_navigation_button(cx),
            self.navigation_button(Page::Downloads, cx),
        ]
        .into_iter()
        .map(IntoElement::into_any_element);
        let footer = [
            Page::Settings,
            #[cfg(feature = "dev-tools")]
            Page::Debug,
            #[cfg(feature = "dev-tools")]
            Page::ComponentPreview,
        ]
        .map(|page| self.navigation_button(page, cx).into_any_element());
        navigation_rail("main-sidebar", primary, footer)
    }

    fn navigation_button(&self, page: Page, cx: &Context<'_, Self>) -> Button {
        navigation_tile(
            ElementId::Name(page.navigation_id().into()),
            page.icon(),
            page.label(cx),
            self.page == page,
            cx,
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            view.navigate(page, window, cx);
        }))
    }

    pub(super) fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<'_, Self>) {
        if page == Page::Instances && self.page != page {
            self.check_instance_directories(cx);
        }
        if (self.page == Page::Downloads) != (page == Page::Downloads) {
            self.downloads
                .update(cx, |view, cx| view.set_visible(page == Page::Downloads, cx));
        }
        let page_changed = self.page != page;
        let content_was_open = self.content_surface_is_open();
        let discover_changed =
            page_changed && (self.page == Page::Discover || page == Page::Discover);
        self.page = page;
        if discover_changed {
            self.discover.update(cx, |view, cx| view.open_catalog(cx));
        }
        match (self.content_surface_is_open(), page_changed) {
            (true, true) => self.open_content_index(window, cx),
            (true, false) => self.sync_content_index(window, cx),
            (false, _) if content_was_open => self.close_content_index(cx),
            _ => (),
        }
        cx.notify();
    }

    pub(super) fn observe_instance_window(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.observe_window_activation(window, Self::instance_window_activation)
            .detach();
    }

    fn instance_window_activation(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.page == Page::Discover && window.is_window_active() {
            self.discover
                .update(cx, |view, cx| view.load_instance_inventory(cx));
        }
        if self.page == Page::Instances && window.is_window_active() {
            self.check_instance_directories(cx);
        }
    }

    fn render_header(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let header = v_flex().gap_2();
        #[cfg(feature = "dev-tools")]
        if self.page == Page::ComponentPreview {
            return header.child(Label::new(self.page.label(cx)).text_xl());
        }
        header
            .child(
                h_flex()
                    .justify_between()
                    .child(Label::new(self.page.label(cx)).text_xl())
                    .child(
                        Button::new("reload-all")
                            .label(tr(cx, "navigation.reload"))
                            .disabled(self.settings_client.is_none())
                            .on_click(cx.listener(|view, _, window, cx| view.reload(window, cx))),
                    ),
            )
            .children(self.render_notices(cx))
    }

    /// The settings notice and the latest operation result, when either exists.
    fn render_notices(&self, cx: &Context<'_, Self>) -> Option<axlauncher_ui::Div> {
        let notice = self.notice.clone().or_else(|| {
            self.settings
                .as_ref()
                .and_then(|settings| crate::settings_notice(settings.origin(), cx))
        });
        if notice.is_none() && self.operation_feedback.is_none() {
            return None;
        }
        Some(
            v_flex()
                .gap_2()
                .children(notice.map(|notice| {
                    Label::new(notice)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                }))
                .when_some(self.operation_feedback.as_ref(), |notices, feedback| {
                    notices.child(self.render_operation_feedback(feedback, cx))
                }),
        )
    }

    /// Pages that draw their own toolbar band edge to edge and manage their scrolling.
    fn page_is_full_bleed(&self) -> bool {
        matches!(self.page, Page::Discover | Page::InstanceContent(_))
    }

    fn render_operation_feedback(
        &self,
        feedback: &Result<String, String>,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let (message, color) = match feedback {
            Ok(message) => (message, cx.theme().success),
            Err(message) => (message, cx.theme().danger),
        };
        h_flex()
            .gap_2()
            .child(
                Label::new(message.clone())
                    .min_w_0()
                    .text_sm()
                    .text_color(color),
            )
            .child(
                Button::new("dismiss-operation-feedback")
                    .small()
                    .label(tr(cx, "navigation.dismiss-feedback"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.operation_feedback = None;
                        cx.notify();
                    })),
            )
    }

    fn page_sections(&mut self, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        match self.page {
            Page::Home => vec![
                self.render_home(cx),
                self.accounts.clone().into_any_element(),
            ],
            Page::Instances => vec![self.render_instances(cx)],
            Page::InstanceContent(_) => vec![self.render_instance_content(cx)],
            Page::Discover => vec![self.discover.clone().into_any_element()],
            Page::Downloads => vec![self.downloads.clone().into_any_element()],
            Page::Settings => vec![
                self.render_environment(self.render_language_picker(cx), cx),
                self.render_memory(cx),
                self.java.clone().into_any_element(),
                self.render_download_limits(cx),
                self.render_service_sources(cx),
            ],
            #[cfg(feature = "dev-tools")]
            Page::ComponentPreview => vec![self.component_preview.clone().into_any_element()],
            #[cfg(feature = "dev-tools")]
            Page::Debug => vec![
                self.content_debug.clone().into_any_element(),
                self.render_launch(cx),
                self.render_download_debug(cx),
                self.render_activity(cx),
            ],
        }
    }
    #[cfg(feature = "dev-tools")]
    fn render_download_debug(&self, cx: &Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        GroupBox::new()
            .id("download-debug")
            .title(
                Label::new(tr(cx, "navigation.download-debug"))
                    .text_sm()
                    .text_color(muted),
            )
            .child(self.download_debug.clone())
            .into_any_element()
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // A client-decorated Linux window rounds its corners; every fill that
        // touches one follows the radius.
        let radii = axlauncher_ui::kit::component::window_corner_radii(window, cx);
        v_flex()
            .size_full()
            .rounded_tl(radii.top_left)
            .rounded_tr(radii.top_right)
            .rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
            .bg(cx.theme().title_bar)
            .child(shell_title_bar(
                axlauncher_core::BRAND_NAME,
                tr(cx, "window.close"),
                tr(cx, "window.exit-fullscreen"),
                window,
                cx,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.render_sidebar(cx))
                    .child(self.render_page(cx).rounded_br(radii.bottom_right)),
            )
    }
}

impl RootView {
    fn render_page(&mut self, cx: &mut Context<'_, Self>) -> axlauncher_ui::Div {
        let page = v_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .bg(cx.theme().background)
            .rounded_tl(PAGE_RADIUS)
            .overflow_hidden();
        if self.page_is_full_bleed() {
            return page
                .children(self.render_notices(cx).map(|notices| notices.px_6().py_2()))
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .children(self.page_sections(cx)),
                );
        }
        page.gap_4()
            .child(div().px_6().pt_6().child(self.render_header(cx)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .px_6()
                    .pb_6()
                    .gap_5()
                    .overflow_y_scrollbar()
                    .id(ElementId::Name(
                        format!("page-scroll-{}", self.page.navigation_id()).into(),
                    ))
                    .children(self.page_sections(cx)),
            )
    }
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/panel/shell.rs"]
mod tests;
