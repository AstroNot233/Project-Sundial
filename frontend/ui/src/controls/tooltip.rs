// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Centered, margin-free hover tooltip presentation for Quiet controls.

use std::time::Duration;

use gpui_kit::base::{
    ElementExt as _, Positioner, TestSupportExt as _, Tooltip as BaseTooltip, TooltipDefaults,
};
use gpui_kit::prelude::FluentBuilder as _;

use crate::gpui::{
    AvailableSpace, Element, GlobalElementId, InspectorElementId, LayoutId, Point, Position, Size,
    Style,
};
use crate::{
    ActiveTheme as _, AnyElement, AnyView, App, Bounds, Context, ElementId,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Placement,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, Task, Tooltip,
    Window, deferred, div,
    palette::{overlay_border, overlay_surface},
    px, relative,
};

const TOOLTIP_GAP: Pixels = px(6.);
const TOOLTIP_VIEWPORT_MARGIN: Pixels = px(8.);
const TOOLTIP_MAX_WIDTH: Pixels = px(280.);
const TOOLTIP_LAYER_PRIORITY: usize = 200;

#[derive(Default)]
struct HoverTooltipState {
    bounds: Option<Bounds<Pixels>>,
    visible: bool,
    pressed_while_hovered: bool,
    epoch: usize,
    show_task: Option<Task<()>>,
}

pub(crate) struct HoverTooltipSpec {
    pub(crate) tooltip: SharedString,
    pub(crate) placement: Option<Placement>,
    pub(crate) show_delay: Option<Duration>,
}

/// Interactive wrapper element that shows a centered hover tooltip without changing
/// the child's outer layout participation.
pub(crate) fn hover_tooltip_host(
    id: ElementId,
    inner: AnyElement,
    mut inner_layout_style: StyleRefinement,
    spec: HoverTooltipSpec,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state(id.clone(), cx, |_, _| HoverTooltipState::default());
    let (visible, bounds) = {
        let current = state.read(cx);
        (current.visible, current.bounds)
    };

    let mut host = div().id(id).flex().flex_col().items_stretch();
    apply_layout_participation(&mut inner_layout_style, host.style());

    let prepaint_state = state.clone();
    let down_state = state.clone();
    let show_delay = spec.show_delay;

    host.on_prepaint(move |measured, _, cx| {
        prepaint_state.update(cx, |current, _| {
            current.bounds = Some(measured);
        });
    })
    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
        dismiss_on_press(&down_state, cx);
    })
    .on_hover(move |hovered, window, cx| {
        handle_hover(*hovered, show_delay, &state, window, cx);
    })
    .child(inner)
    .when_some(
        visible.then_some(bounds).flatten(),
        |this, trigger_bounds| {
            let bubble = render_tooltip_bubble(spec.tooltip.clone(), cx);
            let positioned = Positioner::side(trigger_bounds)
                .offset(TOOLTIP_GAP)
                .margin(TOOLTIP_VIEWPORT_MARGIN)
                .when_some(spec.placement, |pos, preferred| pos.placement(preferred))
                .child(bubble)
                .into_any_element();
            this.child(
                deferred(TooltipLayer { popup: positioned }).with_priority(TOOLTIP_LAYER_PRIORITY),
            )
        },
    )
    .into_any_element()
}

struct TooltipLayer {
    popup: AnyElement,
}

impl Element for TooltipLayer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout_id = window.request_layout(
            Style {
                position: Position::Absolute,
                ..Style::default()
            },
            [],
            cx,
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let viewport = window.viewport_size();
        let available = Size::new(
            AvailableSpace::Definite(viewport.width),
            AvailableSpace::Definite(viewport.height),
        );
        let _focus = self
            .popup
            .prepaint_as_root(Point::default(), available, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.popup.paint(window, cx);
    }
}

impl IntoElement for TooltipLayer {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

pub(crate) fn extract_layout_participation(inner: &mut StyleRefinement) -> StyleRefinement {
    let mut outer = StyleRefinement::default();
    apply_layout_participation(inner, &mut outer);
    if outer.size.width.is_some() {
        inner.size.width = Some(relative(1.0).into());
    }
    if outer.size.height.is_some() {
        inner.size.height = Some(relative(1.0).into());
    }
    if outer.flex_grow.is_some() {
        inner.flex_grow = outer.flex_grow;
    }
    outer
}

fn apply_layout_participation(from: &mut StyleRefinement, to: &mut StyleRefinement) {
    to.margin = std::mem::take(&mut from.margin);
    to.position = from.position.take();
    to.inset = std::mem::take(&mut from.inset);
    to.grid_location = from.grid_location.take();
    to.align_self = from.align_self.take();
    to.flex_basis = from.flex_basis.take();
    to.flex_grow = from.flex_grow.take();
    to.flex_shrink = from.flex_shrink.take();
    to.size = std::mem::take(&mut from.size);
    to.min_size = std::mem::take(&mut from.min_size);
    to.max_size = std::mem::take(&mut from.max_size);
}

fn dismiss_on_press(state: &crate::Entity<HoverTooltipState>, cx: &mut App) {
    state.update(cx, |current, cx| {
        current.pressed_while_hovered = true;
        current.epoch += 1;
        current.show_task = None;
        if current.visible {
            current.visible = false;
            cx.notify();
        }
    });
}

fn handle_hover(
    hovered: bool,
    show_delay: Option<Duration>,
    state: &crate::Entity<HoverTooltipState>,
    window: &mut Window,
    cx: &mut App,
) {
    if !hovered {
        state.update(cx, |current, cx| {
            clear_hover_tooltip(current, cx);
        });
        return;
    }

    state.update(cx, |current, cx| {
        schedule_tooltip_show(current, show_delay, window, cx);
    });
}

fn clear_hover_tooltip(state: &mut HoverTooltipState, cx: &mut Context<'_, HoverTooltipState>) {
    state.pressed_while_hovered = false;
    state.epoch += 1;
    state.show_task = None;
    if state.visible {
        state.visible = false;
        cx.notify();
    }
}

fn schedule_tooltip_show(
    state: &mut HoverTooltipState,
    show_delay: Option<Duration>,
    window: &mut Window,
    cx: &mut Context<'_, HoverTooltipState>,
) {
    if state.pressed_while_hovered || state.visible {
        return;
    }

    state.epoch += 1;
    let epoch = state.epoch;
    let delay = show_delay.unwrap_or_else(|| TooltipDefaults::global(cx).show_delay());
    if delay.is_zero() {
        state.visible = true;
        state.show_task = None;
        cx.notify();
        return;
    }

    state.show_task = Some(cx.spawn_in(window, async move |weak, cx| {
        cx.background_executor().timer(delay).await;
        let Ok(()) = weak.update_in(cx, |current, _, cx| {
            apply_delayed_show(current, epoch, cx);
        }) else {
            return;
        };
    }));
}

fn apply_delayed_show(
    state: &mut HoverTooltipState,
    epoch: usize,
    cx: &mut Context<'_, HoverTooltipState>,
) {
    if state.epoch != epoch || state.pressed_while_hovered {
        return;
    }
    state.visible = true;
    state.show_task = None;
    cx.notify();
}

fn render_tooltip_bubble(label: SharedString, cx: &App) -> impl crate::IntoElement {
    BaseTooltip::new("quiet-tooltip-popup")
        .font_family(cx.theme().font_family.clone())
        .child(
            div()
                .id("quiet-tooltip-bubble")
                .test_support()
                .bg(overlay_surface(cx))
                .text_color(cx.theme().popover_foreground)
                .border_1()
                .border_color(overlay_border(cx))
                .shadow_md()
                .rounded(px(6.))
                .px(px(10.))
                .py(px(6.))
                .max_w(TOOLTIP_MAX_WIDTH)
                .text_xs()
                .text_center()
                .child(label),
        )
}

/// Builds a tooltip for text truncation or other non-button triggers.
/// Icon buttons can use Kit's managed `tooltip` and `tooltip_placement` builders.
pub fn quiet_tooltip(label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::new(label.into())
        .m_0()
        .justify_center()
        .bg(overlay_surface(cx))
        .border_color(overlay_border(cx))
        .px(px(10.))
        .py(px(6.))
        .max_w(px(280.))
        .rounded(px(6.))
        .text_xs()
        .text_center()
        .build(window, cx)
}
