// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Discover's provider, search mode and sort controls.

use std::rc::Rc;

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, Button, Context, IconName, IntoElement, Label, QuietMenu,
    QuietMenuItem, RadioGroup, Sizable, Window, div, filter_button, h_flex, primary_button,
    quiet_dropdown, search_input, toolbar_surface,
};

use super::super::{Discover, MODES, Mode, PROVIDERS, Provider, SearchSort, sort_options, tr};

impl Discover {
    pub(super) fn render_controls(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let modes = RadioGroup::horizontal("catalog-mode")
            .children(MODES.map(|mode| tr(cx, mode.label())))
            .selected_index(MODES.iter().position(|mode| *mode == self.mode))
            .on_change(cx.listener(Self::select_mode));
        let input_label = tr(cx, self.input_label());
        let loading = self.request.is_some();
        toolbar_surface(cx)
            .rounded_lg()
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .child(self.render_provider(cx))
                    .child(modes),
            )
            .when(
                self.mode == Mode::Search && self.instance_search().is_none()
                    || (self.mode == Mode::Project && self.provider == Provider::CurseForge),
                |controls| controls.child(self.render_kind_picker(cx)),
            )
            .when(self.mode == Mode::Search, |controls| {
                controls.child(self.render_sort(cx))
            })
            .child(Label::new(input_label).text_sm())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().min_w_0().flex_1().child(
                            search_input(&self.input, false, false, cx)
                                .id("catalog-query")
                                .aria_label(input_label),
                        ),
                    )
                    .child(
                        primary_button("catalog-run", self.submit_disabled(), cx)
                            .label(tr(cx, self.mode.action()))
                            .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx))),
                    )
                    .when(loading, |row| {
                        row.child(
                            Button::new("catalog-cancel")
                                .small()
                                .label(tr(cx, "discover.cancel"))
                                .on_click(cx.listener(|view, _, _, cx| view.cancel(cx))),
                        )
                    }),
            )
    }

    fn render_provider(&self, cx: &Context<'_, Self>) -> AnyElement {
        let current = provider_label(self.provider);
        let selected = self.provider;
        let select: Rc<IndexSelection> = Rc::new(cx.listener(Self::select_provider));
        quiet_dropdown(
            filter_button("catalog-source", IconName::Globe, cx)
                .label(current)
                .accessibility_label(format!("{} · {current}", tr(cx, "discover.source"))),
            Anchor::TopLeft,
            false,
            move |menu, _, cx| provider_menu(menu, selected, &select, cx),
        )
    }

    fn render_sort(&self, cx: &Context<'_, Self>) -> AnyElement {
        let current = sort_options(self.provider)
            .find(|(sort, _)| *sort == self.sort)
            .map_or("discover.sort.automatic", |(_, key)| key);
        let sort = tr(cx, "discover.sort.label");
        let label = format!("{sort} · {}", tr(cx, current));
        let (provider, selected) = (self.provider, self.sort);
        let select: Rc<IndexSelection> = Rc::new(cx.listener(Self::select_sort));
        quiet_dropdown(
            filter_button("catalog-sort", IconName::ChevronDown, cx).label(label),
            Anchor::TopLeft,
            false,
            move |menu, _, cx| sort_menu(menu, provider, selected, &select, cx),
        )
    }

    /// Instance search needs a resolved compatibility target before it can run.
    fn submit_disabled(&self) -> bool {
        self.request.is_some() || (self.instance_search().is_some() && self.target().is_none())
    }

    fn input_label(&self) -> &'static str {
        match (self.mode, self.provider) {
            (Mode::Search, _) => "discover.search-terms",
            (Mode::Project, _) => "discover.project-key",
            (Mode::Match, Provider::Modrinth) => "discover.sha1",
            (Mode::Match, Provider::CurseForge) => "discover.fingerprint",
        }
    }
}

type IndexSelection = dyn Fn(&usize, &mut Window, &mut App);

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Modrinth => "Modrinth",
        Provider::CurseForge => "CurseForge",
    }
}

fn provider_menu(
    mut menu: QuietMenu,
    selected: Provider,
    select: &Rc<IndexSelection>,
    cx: &App,
) -> QuietMenu {
    menu = menu.section(tr(cx, "discover.source"));
    for (index, provider) in PROVIDERS.into_iter().enumerate() {
        let select = select.clone();
        let item = QuietMenuItem::new(provider_label(provider)).checked(provider == selected);
        menu = menu.item(item.on_click(move |window, cx| select(&index, window, cx)));
    }
    menu
}

fn sort_menu(
    mut menu: QuietMenu,
    provider: Provider,
    selected: Option<SearchSort>,
    select: &Rc<IndexSelection>,
    cx: &App,
) -> QuietMenu {
    menu = menu.section(tr(cx, "discover.sort.label"));
    for (index, (sort, key)) in sort_options(provider).enumerate() {
        let select = select.clone();
        let item = QuietMenuItem::new(tr(cx, key)).checked(sort == selected);
        menu = menu.item(item.on_click(move |window, cx| select(&index, window, cx)));
    }
    menu
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Search => "discover.search",
            Self::Project => "discover.project",
            Self::Match => "discover.match",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Search => "discover.search",
            Self::Project => "discover.view-project",
            Self::Match => "discover.match-action",
        }
    }
}
