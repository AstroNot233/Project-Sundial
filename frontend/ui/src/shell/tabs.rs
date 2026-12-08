// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet-drawn tab lists on GPUI Kit's unstyled `base::Tabs`: the segmented
//! selector and the folder tabs. Base owns the tab-list semantics, roving
//! focus, arrow-key navigation and activation; this module owns every pixel.

use std::rc::Rc;

use gpui_kit::{
    base::{Tab, Tabs},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, AnyElement, App, Div, ElementId, Icon, InteractiveElement, IntoElement, Palette,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, h_flex, px, rgba, tokens,
};

type ChangeHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

const SEGMENT_HEIGHT: crate::Pixels = px(26.);
const SEGMENT_RADIUS: crate::Pixels = px(8.);
const SEGMENT_INSET: crate::Pixels = px(8.);
const SEGMENT_GAP: crate::Pixels = px(2.);
const FOLDER_INSET: crate::Pixels = px(14.);
const FOLDER_GAP: crate::Pixels = px(7.);
const FOLDER_ICON: crate::Pixels = px(15.);
const FOLDER_COUNT_TEXT: crate::Pixels = px(11.);
const FOLDER_COUNT_LINE: crate::Pixels = px(16.);

struct Item {
    icon: Option<Icon>,
    label: SharedString,
    count: Option<SharedString>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Segmented,
    Folder,
}

/// A controlled tab list in Quiet's segmented or folder shape.
///
/// The owner keeps the selected index and supplies it again after
/// [`QuietTabs::on_change`] reports an activation.
#[derive(IntoElement)]
pub struct QuietTabs {
    id: ElementId,
    shape: Shape,
    items: Vec<Item>,
    selected: usize,
    on_change: Option<ChangeHandler>,
}

impl QuietTabs {
    /// An inset selector whose selected segment shows its caption beside the icon.
    pub fn segmented(id: impl Into<ElementId>) -> Self {
        Self::new(id, Shape::Segmented)
    }

    /// A row of folder tabs whose selected tab merges into the surface below.
    pub fn folder(id: impl Into<ElementId>) -> Self {
        Self::new(id, Shape::Folder)
    }

    fn new(id: impl Into<ElementId>, shape: Shape) -> Self {
        Self {
            id: id.into(),
            shape,
            items: Vec::new(),
            selected: 0,
            on_change: None,
        }
    }

    /// Appends a tab with a label and an optional icon.
    pub fn tab(mut self, icon: Option<Icon>, label: impl Into<SharedString>) -> Self {
        self.items.push(Item {
            icon,
            label: label.into(),
            count: None,
        });
        self
    }

    /// Appends a folder tab with a trailing count, such as the number of items it lists.
    pub fn counted_tab(
        mut self,
        icon: Option<Icon>,
        label: impl Into<SharedString>,
        count: impl Into<SharedString>,
    ) -> Self {
        self.items.push(Item {
            icon,
            label: label.into(),
            count: Some(count.into()),
        });
        self
    }

    /// Marks the tab at `index` as selected.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Reports the index of an activated tab.
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for QuietTabs {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            shape,
            items,
            selected,
            on_change,
        } = self;
        let size = items.len();
        let tabs: Vec<AnyElement> = items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let tab = TabSpec {
                    id: ElementId::NamedChild(
                        std::sync::Arc::new(id.clone()),
                        index.to_string().into(),
                    ),
                    index,
                    size,
                    selected: index == selected,
                    on_change: on_change.clone(),
                };
                match shape {
                    Shape::Segmented => segment(tab, item, cx),
                    Shape::Folder => folder_tab(tab, item, cx),
                }
            })
            .collect();
        let list = Tabs::new(id).flex().flex_row().children(tabs);
        match shape {
            Shape::Segmented => segmented_track(list, cx).into_any_element(),
            Shape::Folder => list
                .items_end()
                .gap(SEGMENT_GAP)
                .min_h(tokens::TAB_BAR_HEIGHT)
                .into_any_element(),
        }
    }
}

struct TabSpec {
    id: ElementId,
    index: usize,
    size: usize,
    selected: bool,
    on_change: Option<ChangeHandler>,
}

fn base_tab(spec: TabSpec, label: SharedString, cx: &App) -> Tab {
    let TabSpec {
        id,
        index,
        size,
        selected,
        on_change,
    } = spec;
    let ring = cx.theme().ring;
    Tab::new(id)
        .border_1()
        .border_color(cx.theme().transparent)
        .focus_visible(move |style| style.border_color(ring))
        .selected(selected)
        .accessibility_label(label)
        .set_position(index + 1, size)
        .when_some(on_change, |tab, handler| {
            tab.on_click(move |_, window, cx| handler(&index, window, cx))
        })
}

fn segmented_track(list: Tabs, cx: &App) -> Tabs {
    let colors = Palette::current(cx).colors();
    list.items_center()
        .self_start()
        .gap(SEGMENT_GAP)
        .h(tokens::SELECT_HEIGHT)
        .p(tokens::SEGMENT_PADDING)
        .rounded(tokens::GLASS_RADIUS)
        .bg(colors.recessed())
        .shadow(colors.recessed_elevation())
}

fn segment(spec: TabSpec, item: Item, cx: &App) -> AnyElement {
    let colors = Palette::current(cx).colors();
    let selected = spec.selected;
    let foreground = if selected {
        cx.theme().foreground
    } else {
        cx.theme().muted_foreground
    };
    let hover = rgba(colors.icon_button_hover);
    let show_label = selected || item.icon.is_none();
    let content = h_flex()
        .gap(tokens::COMPACT_INLINE_GAP)
        .text_color(foreground)
        .children(
            item.icon
                .map(|icon| icon.size(tokens::SEGMENT_ICON_SIZE).text_color(foreground)),
        )
        .when(show_label, |content| {
            content.child(
                div()
                    .text_size(tokens::SELECT_TEXT)
                    .line_height(tokens::SELECT_LINE)
                    .font_weight(tokens::SELECT_WEIGHT)
                    .child(item.label.clone()),
            )
        });
    base_tab(spec, item.label, cx)
        .h(SEGMENT_HEIGHT)
        .px(SEGMENT_INSET)
        .rounded(SEGMENT_RADIUS)
        .cursor_pointer()
        .when(selected, |tab| {
            tab.bg(cx.theme().button_secondary_hover)
                .shadow(colors.secondary_elevation())
        })
        .when(!selected, |tab| tab.hover(move |style| style.bg(hover)))
        .child(content)
        .into_any_element()
}

fn folder_tab(spec: TabSpec, item: Item, cx: &App) -> AnyElement {
    let colors = Palette::current(cx).colors();
    let selected = spec.selected;
    let muted = cx.theme().muted_foreground;
    let (foreground, weight) = if selected {
        (cx.theme().foreground, tokens::ACTION_WEIGHT)
    } else {
        (muted, tokens::INPUT_WEIGHT)
    };
    let content: Div = h_flex()
        .gap(FOLDER_GAP)
        .children(
            item.icon
                .map(|icon| icon.size(FOLDER_ICON).text_color(foreground)),
        )
        .child(
            div()
                .text_size(tokens::SELECT_TEXT)
                .line_height(tokens::SELECT_LINE)
                .font_weight(weight)
                .text_color(foreground)
                .child(item.label.clone()),
        )
        .children(item.count.map(|count| {
            div()
                .text_size(FOLDER_COUNT_TEXT)
                .line_height(FOLDER_COUNT_LINE)
                .font_weight(tokens::SELECT_WEIGHT)
                .text_color(muted)
                .child(count)
        }));
    base_tab(spec, item.label, cx)
        .h(tokens::TAB_HEIGHT)
        .px(FOLDER_INSET)
        .rounded_t(tokens::CONTROL_RADIUS)
        .cursor_pointer()
        .when(selected, |tab| {
            tab.bg(cx.theme().background)
                .shadow(colors.highlight_elevation())
        })
        .when(!selected, |tab| {
            let hover = rgba(colors.icon_button_hover);
            tab.hover(move |style| style.bg(hover))
        })
        .child(content)
        .into_any_element()
}
