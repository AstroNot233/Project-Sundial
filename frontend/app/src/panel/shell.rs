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
    ActiveTheme, AnyElement, Button, ButtonVariants, Context, Disableable, ElementId, Entity, Icon,
    IconName, IntoElement, Label, Render, ScrollableElement, Sidebar, SidebarMenu, Sizable,
    StyledExt, Window, div, h_flex, v_flex,
};

use crate::{discover::InstanceSearch, i18n::tr};

use super::RootView;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Home,
    Instances,
    InstanceContent(InstanceId),
    Discover,
    Downloads,
    Settings,
    #[cfg(feature = "dev-tools")]
    Debug,
}

impl Page {
    fn label(self, cx: &axlauncher_ui::App) -> &'static str {
        match self {
            Self::Home => tr(cx, "navigation.home"),
            Self::Instances => tr(cx, "navigation.instances"),
            Self::InstanceContent(_) => tr(cx, "instances.content"),
            Self::Discover => tr(cx, "navigation.discover"),
            Self::Downloads => tr(cx, "navigation.downloads"),
            Self::Settings => tr(cx, "navigation.settings"),
            #[cfg(feature = "dev-tools")]
            Self::Debug => tr(cx, "navigation.debug"),
        }
    }

    fn navigation_id(self) -> &'static str {
        match self {
            Self::Home => "navigate-home",
            Self::Instances | Self::InstanceContent(_) => "navigate-instances",
            Self::Discover => "navigate-discover",
            Self::Downloads => "navigate-downloads",
            Self::Settings => "navigate-settings",
            #[cfg(feature = "dev-tools")]
            Self::Debug => "navigate-debug",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Home => IconName::LayoutDashboard,
            Self::Instances | Self::InstanceContent(_) => IconName::Folder,
            Self::Discover => IconName::Globe,
            Self::Downloads => IconName::ArrowDown,
            Self::Settings => IconName::Settings,
            #[cfg(feature = "dev-tools")]
            Self::Debug => IconName::SquareTerminal,
        }
    }
}

impl RootView {
    pub(super) fn show_instance_content(
        &mut self,
        id: InstanceId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.navigate(Page::InstanceContent(id), window, cx);
    }

    fn render_instance_content(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let back = Button::new("instance-content-back")
            .label(tr(cx, "instances.content-back"))
            .small()
            .on_click(
                cx.listener(|view, _, window, cx| view.navigate(Page::Instances, window, cx)),
            );
        let instance = self
            .content_instance()
            .and_then(|id| self.content_instance_entry(id));
        let header = h_flex().gap_3().child(back);
        match instance {
            Some(instance) => v_flex()
                .gap_4()
                .child(
                    header
                        .child(Label::new(instance.name().to_owned()))
                        .children(self.add_instance_content(instance, cx)),
                )
                .child(self.content_index.clone())
                .into_any_element(),
            None => v_flex()
                .gap_4()
                .child(header)
                .child(Label::new(tr(cx, "content-index.no-instance")))
                .into_any_element(),
        }
    }

    fn add_instance_content(
        &self,
        entry: &axlauncher_core::desktop::instance_model::Instance,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        let instance = entry.content_instance()?;
        entry.game()?.base()?;
        let service = self
            .content_index
            .read(cx)
            .content_service(self.paths.clone()?);
        let name = entry.name().to_owned();
        Some(
            Button::new("instance-add-content")
                .label(tr(cx, "content-cart.add-content"))
                .small()
                .outline()
                .on_click(cx.listener(move |view, _, window, cx| {
                    let source =
                        InstanceSearch::new(instance.clone(), name.clone(), service.clone());
                    view.discover_instance(source, window, cx);
                })),
        )
    }

    fn discover_instance(
        &mut self,
        source: Option<InstanceSearch>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(source) = source else {
            return;
        };
        self.navigate(Page::Discover, window, cx);
        self.discover
            .update(cx, |view, cx| view.open_instance(source, window, cx));
    }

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

    fn render_sidebar(&self, cx: &Context<'_, Self>) -> Sidebar<SidebarMenu> {
        let collapsed = self.sidebar_collapsed;
        let toggle_label = if collapsed {
            tr(cx, "navigation.sidebar.expand")
        } else {
            tr(cx, "navigation.sidebar.collapse")
        };
        let toggle = sidebar_button(
            "toggle-sidebar",
            IconName::Menu,
            toggle_label,
            (!collapsed).then_some("Axolotl"),
        )
        .tooltip(toggle_label)
        .on_click(cx.listener(|view, _, _, cx| {
            view.sidebar_collapsed = !view.sidebar_collapsed;
            cx.notify();
        }));

        // The Button controls keep both groups keyboard-operable.
        let footer = v_flex()
            .w_full()
            .gap_1()
            .child(self.navigation_button(Page::Settings, cx));
        #[cfg(feature = "dev-tools")]
        let footer = footer.child(self.navigation_button(Page::Debug, cx));
        Sidebar::new("main-sidebar")
            .w_40()
            .collapsed(collapsed)
            .header(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(toggle)
                    .child(self.navigation_button(Page::Home, cx))
                    .child(self.navigation_button(Page::Instances, cx))
                    .child(self.navigation_button(Page::Discover, cx))
                    .child(self.navigation_button(Page::Downloads, cx)),
            )
            .footer(footer)
    }

    fn navigation_button(&self, page: Page, cx: &Context<'_, Self>) -> Button {
        let label = page.label(cx);
        sidebar_button(
            ElementId::Name(page.navigation_id().into()),
            page.icon(),
            label,
            (!self.sidebar_collapsed).then_some(label),
        )
        .toggled(
            self.page == page || (self.content_instance().is_some() && page == Page::Instances),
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
        self.page = page;
        if page == Page::Discover {
            self.discover.update(cx, |view, cx| view.open_catalog(cx));
        }
        if self.content_surface_is_open() {
            self.sync_content_index(window, cx);
        }
        cx.notify();
    }

    pub(super) fn observe_instance_window(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.observe_window_activation(window, Self::instance_window_activation)
            .detach();
    }

    fn instance_window_activation(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.page == Page::Instances && window.is_window_active() {
            self.check_instance_directories(cx);
        }
    }

    fn render_header(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .child(Label::new(self.page.label(cx)).text_xl())
                    .child(
                        Button::new("reload-all")
                            .label(tr(cx, "navigation.reload"))
                            .ghost()
                            .disabled(self.paths.is_none())
                            .on_click(cx.listener(|view, _, window, cx| view.reload(window, cx))),
                    ),
            )
            .when_some(
                self.notice.clone().or_else(|| {
                    self.settings
                        .as_ref()
                        .and_then(|settings| crate::settings_notice(settings.origin(), cx))
                }),
                |header, notice| {
                    header.child(
                        Label::new(notice)
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    )
                },
            )
            .when_some(self.operation_feedback.as_ref(), |header, feedback| {
                header.child(self.render_operation_feedback(feedback, cx))
            })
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
                    .ghost()
                    .label(tr(cx, "navigation.dismiss-feedback"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.operation_feedback = None;
                        cx.notify();
                    })),
            )
    }

    fn page_sections(&mut self, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        match self.page {
            Page::Home => vec![self.accounts.clone().into_any_element()],
            Page::Instances => vec![self.render_instances(Self::show_instance_content, cx)],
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .bg(cx.theme().background)
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .gap_4()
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
                    ),
            )
    }
}

fn sidebar_button(
    id: impl Into<ElementId>,
    icon: IconName,
    label: &'static str,
    text: Option<&'static str>,
) -> Button {
    let button = Button::new(id)
        .small()
        .w_full()
        .ghost()
        .accessibility_label(label);
    match text {
        Some(text) => button.child(
            h_flex()
                .w_full()
                .gap_2()
                .child(Icon::new(icon).size_4().flex_shrink_0())
                .child(text),
        ),
        None => button.icon(icon).tooltip(label),
    }
}
