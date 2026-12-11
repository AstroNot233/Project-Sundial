// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Discover's toolbar: content type, search and source on the first row; sort,
//! the instance filter or the lookup mode on the second.

use std::rc::Rc;

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, Context, DesignIcon, IconName, IntoElement, QuietMenu, QuietMenuItem,
    QuietTabs, Window, active_filter_button, compact_select, filter_button, h_flex, quiet_dropdown,
    search_input, secondary_button, toolbar_divider, toolbar_surface,
};

use super::{Discover, Mode, PROVIDERS, Provider, SearchSort, sort_options, tr};

/// Horizontal inset of the catalog toolbar.
const TOOLBAR_INSET: axlauncher_ui::Pixels = axlauncher_ui::px(24.);
/// Width of the content type trigger on the first row.
const KIND_WIDTH: axlauncher_ui::Pixels = axlauncher_ui::px(90.);

type IndexSelection = dyn Fn(&usize, &mut Window, &mut App);

impl Discover {
    pub(super) fn render_controls(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let input_label = tr(cx, self.input_label());
        let search = search_input(&self.input, false, false, cx)
            .id("catalog-query")
            .aria_label(input_label)
            .flex_1();
        toolbar_surface(cx)
            .px(TOOLBAR_INSET)
            .child(
                h_flex()
                    .w_full()
                    .gap_2p5()
                    .child(self.render_kind(cx))
                    .child(search)
                    .child(self.render_provider(cx)),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .gap_3()
                    .child(self.render_refinements(cx))
                    .child(self.render_trailing(cx)),
            )
    }

    fn render_kind(&self, cx: &Context<'_, Self>) -> AnyElement {
        if let Some(destinations) = self.render_destinations(cx) {
            return destinations;
        }
        compact_select(
            &self.kind_picker,
            self.mode == Mode::Match || self.provider == Provider::BbsMc,
            cx,
        )
        .id("catalog-kind")
        .accessibility_label(tr(cx, "discover.kind.label"))
        .min_w(KIND_WIDTH)
        .into_any_element()
    }

    fn render_refinements(&self, cx: &Context<'_, Self>) -> AnyElement {
        let row = h_flex().gap_2();
        let row = match self.mode {
            Mode::Search => row.child(self.render_sort(cx)),
            Mode::Project | Mode::Match => row,
        };
        row.children(self.render_instance_filter(cx))
            .into_any_element()
    }

    /// The lookup mode while browsing the catalog, or cancel while a lookup runs.
    fn render_trailing(&self, cx: &Context<'_, Self>) -> AnyElement {
        let cancel = self.request.is_some().then(|| {
            secondary_button("catalog-cancel", false, cx)
                .label(tr(cx, "discover.cancel"))
                .on_click(cx.listener(|view, _, _, cx| view.cancel(cx)))
        });
        let modes = self.instance_search().is_none().then(|| self.mode_tabs(cx));
        let show_divider = cancel.is_some() && modes.is_some();
        h_flex()
            .gap_3()
            .children(cancel)
            .when(show_divider, |row| row.child(toolbar_divider(cx)))
            .children(modes)
            .into_any_element()
    }

    fn mode_tabs(&self, cx: &Context<'_, Self>) -> QuietTabs {
        let selected = self
            .modes()
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0);
        let mut tabs = QuietTabs::segmented("catalog-mode");
        for mode in self.modes() {
            tabs = tabs.tab(None, tr(cx, mode.label()));
        }
        tabs.selected_index(selected)
            .on_change(cx.listener(Self::select_mode))
    }

    fn render_provider(&self, cx: &Context<'_, Self>) -> AnyElement {
        let current = provider_label(self.provider);
        let source = tr(cx, "discover.source");
        let selected = self.provider;
        let providers = PROVIDERS.map(|provider| self.supports_provider(provider));
        let select: Rc<IndexSelection> = Rc::new(cx.listener(Self::select_provider));
        quiet_dropdown(
            filter_button("catalog-source", IconName::ChevronDown, cx)
                .label(format!("{source} {current}"))
                .accessibility_label(format!("{source} · {current}")),
            Anchor::TopRight,
            false,
            move |menu, _, cx| provider_menu(menu, selected, providers, &select, cx),
        )
    }

    fn render_sort(&self, cx: &Context<'_, Self>) -> AnyElement {
        let current = sort_options(self.provider)
            .find(|(sort, _)| *sort == self.sort)
            .map_or("discover.sort.automatic", |(_, key)| key);
        let sort = tr(cx, "discover.sort.label");
        let label = format!("{sort} {}", tr(cx, current));
        let (provider, selected) = (self.provider, self.sort);
        let select: Rc<IndexSelection> = Rc::new(cx.listener(Self::select_sort));
        quiet_dropdown(
            filter_button("catalog-sort", IconName::ChevronDown, cx).label(label),
            Anchor::TopLeft,
            false,
            move |menu, _, cx| sort_menu(menu, provider, selected, &select, cx),
        )
    }

    /// The pill that shows and toggles the instance's version and loader filter.
    fn render_instance_filter(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let (summary, active) = self.instance_filter_summary(cx)?;
        let id = "discover-instance-target-filters";
        let button = if active {
            active_filter_button(id, DesignIcon::Funnel, cx)
        } else {
            filter_button(id, DesignIcon::Funnel, cx)
        };
        let action = if active {
            "discover.clear-instance-filters"
        } else {
            "discover.restore-instance-filters"
        };
        Some(
            button
                .label(summary)
                .accessibility_label(tr(cx, action))
                .tooltip(tr(cx, action))
                .on_click(
                    cx.listener(|view, _, window, cx| view.toggle_instance_filters(window, cx)),
                )
                .into_any_element(),
        )
    }

    fn input_label(&self) -> &'static str {
        match (self.mode, self.provider) {
            (Mode::Search, _) => "discover.search-terms",
            (Mode::Project, _) => "discover.project-key",
            (Mode::Match, Provider::Modrinth) => "discover.sha1",
            (Mode::Match, Provider::CurseForge) => "discover.fingerprint",
            (Mode::Match, Provider::BbsMc) => "discover.search-terms",
        }
    }
}

pub(crate) fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Modrinth => "Modrinth",
        Provider::CurseForge => "CurseForge",
        Provider::BbsMc => "BBSMC",
    }
}

fn provider_menu(
    mut menu: QuietMenu,
    selected: Provider,
    providers: [bool; PROVIDERS.len()],
    select: &Rc<IndexSelection>,
    cx: &App,
) -> QuietMenu {
    menu = menu.section(tr(cx, "discover.source"));
    for (index, provider) in PROVIDERS.into_iter().enumerate() {
        if !providers[index] {
            continue;
        }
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
}
