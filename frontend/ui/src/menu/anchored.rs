// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Flipping popup host shared by Quiet dropdowns, filters, and popovers.

use std::rc::Rc;

use crate::gpui::{Bounds, FocusHandle, Subscription, deferred};
use gpui_kit::{
    base::{
        Align, DeferredPopover, ElementExt as _, GlobalState, POPUP_PRIORITY, Placement,
        Positioner,
        actions::{Cancel, Confirm},
    },
    component::Selectable as _,
    prelude::FluentBuilder as _,
};

use crate::{
    Anchor, AnyElement, AnyView, App, Button, Context, DismissEvent, ElementId, Entity,
    EventEmitter, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Render, RenderOnce, WeakEntity, Window, div, px,
};

const POPUP_OFFSET: Pixels = px(4.);
const WINDOW_MARGIN: Pixels = px(8.);

type ViewFactory = Rc<dyn Fn(&Entity<AnchoredHost>, &mut Window, &mut App) -> OpenView>;

struct OpenView {
    view: AnyView,
    focus: FocusHandle,
    _subscription: Subscription,
}

struct AnchoredHost {
    open: bool,
    bounds: Option<Bounds<Pixels>>,
    content: Option<OpenView>,
    previous_focus: Option<FocusHandle>,
    content_focus: FocusHandle,
    _deferred_context: Option<DeferredPopover>,
}

impl AnchoredHost {
    fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            open: false,
            bounds: None,
            content: None,
            previous_focus: None,
            content_focus: cx.focus_handle(),
            _deferred_context: None,
        }
    }

    fn layout(&self) -> (bool, Option<Bounds<Pixels>>, FocusHandle, Option<AnyView>) {
        (
            self.open,
            self.bounds,
            self.content_focus.clone(),
            self.content.as_ref().map(|opened| opened.view.clone()),
        )
    }

    fn record_anchor(host: &Entity<Self>, bounds: Bounds<Pixels>, cx: &mut App) {
        host.update(cx, |host, _| host.bounds = Some(bounds));
    }

    fn open_popup(
        &mut self,
        factory: Option<&ViewFactory>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.previous_focus = window.focused(cx);
        self.open = true;
        self._deferred_context = Some(GlobalState::register_deferred_popover(cx));
        if let Some(build) = factory {
            let host = cx.entity();
            let opened = build(&host, window, cx);
            opened.focus.focus(window, cx);
            self.content = Some(opened);
        } else {
            self.content_focus.focus(window, cx);
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<'_, Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.content = None;
        self.previous_focus = None;
        self._deferred_context = None;
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.open {
            return;
        }
        let restore = self
            .has_focus(window, cx)
            .then(|| self.previous_focus.take())
            .flatten();
        self.close(cx);
        if let Some(previous) = restore {
            previous.focus(window, cx);
        }
    }

    fn toggle_by_key(
        &mut self,
        factory: Option<&ViewFactory>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.open {
            self.dismiss(window, cx);
        } else {
            self.open_popup(factory, window, cx);
        }
    }

    fn toggle_by_click(
        &mut self,
        was_open: bool,
        factory: Option<&ViewFactory>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if was_open {
            self.close(cx);
        } else {
            self.open_popup(factory, window, cx);
        }
    }

    fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.content_focus.contains_focused(window, cx)
            || self
                .content
                .as_ref()
                .is_some_and(|opened| opened.focus.contains_focused(window, cx))
    }
}

/// Anchors a lazily constructed view entity to a Quiet button trigger.
pub(crate) fn anchored_view_popup<V>(
    id: ElementId,
    trigger: Button,
    anchor: Anchor,
    overlay_closable: bool,
    build: impl Fn(&mut Window, &mut App) -> Entity<V> + 'static,
) -> AnyElement
where
    V: Render + Focusable + EventEmitter<DismissEvent> + 'static,
{
    let build = Rc::new(build);
    let factory: ViewFactory = Rc::new(move |host, window, cx| {
        let view = build(window, cx);
        let focus = view.focus_handle(cx);
        let weak_host = host.downgrade();
        let subscription = window.subscribe(&view, cx, move |_, _: &DismissEvent, window, cx| {
            dismiss_weak(&weak_host, window, cx);
        });
        OpenView {
            view: view.into(),
            focus,
            _subscription: subscription,
        }
    });

    AnchoredPopup {
        id,
        trigger,
        anchor,
        overlay_closable,
        factory: Some(factory),
        element_content: None,
    }
    .into_any_element()
}

/// Anchors a custom element surface to a Quiet button trigger.
pub(crate) fn anchored_element_popup(
    id: ElementId,
    trigger: Button,
    anchor: Anchor,
    overlay_closable: bool,
    content: AnyElement,
) -> AnyElement {
    AnchoredPopup {
        id,
        trigger,
        anchor,
        overlay_closable,
        factory: None,
        element_content: Some(content),
    }
    .into_any_element()
}

#[derive(gpui_kit::IntoElement)]
struct AnchoredPopup {
    id: ElementId,
    trigger: Button,
    anchor: Anchor,
    overlay_closable: bool,
    factory: Option<ViewFactory>,
    element_content: Option<AnyElement>,
}

impl RenderOnce for AnchoredPopup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state_id = ElementId::Name(format!("quiet-anchored-host:{:?}", self.id).into());
        let host = window.use_keyed_state(state_id, cx, |_, cx| AnchoredHost::new(cx));
        let (open, bounds, content_focus, view) = host.read(cx).layout();
        if open && bounds.is_none() {
            window.request_animation_frame();
        }

        let trigger = wrap_trigger(
            self.id.clone(),
            self.trigger,
            open,
            &host,
            self.factory.as_ref(),
        );
        let Some(bounds) = bounds.filter(|_| open) else {
            return div().child(trigger).into_any_element();
        };

        let popup = view
            .map(|view| view.into_any_element())
            .or(self.element_content)
            .unwrap_or_else(|| div().into_any_element());
        let surface = wrap_popup_surface(popup, &content_focus, self.overlay_closable, &host);
        let positioned = position_popup(surface, bounds, self.anchor);

        div().child(trigger).child(positioned).into_any_element()
    }
}

fn wrap_trigger(
    id: ElementId,
    trigger: Button,
    was_open: bool,
    host: &Entity<AnchoredHost>,
    factory: Option<&ViewFactory>,
) -> AnyElement {
    let trigger_id = ElementId::Name(format!("quiet-anchored-trigger:{id:?}").into());
    let bounds_host = host.clone();
    let click_host = host.clone();
    let key_host = host.clone();
    let click_factory = factory.cloned();
    let key_factory = factory.cloned();

    div()
        .id(trigger_id)
        .key_context("Popover")
        .on_prepaint(move |bounds, _, cx| AnchoredHost::record_anchor(&bounds_host, bounds, cx))
        .on_action(move |_: &Confirm, window, cx| {
            key_host.update(cx, |host, cx| {
                host.toggle_by_key(key_factory.as_ref(), window, cx);
            });
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            click_host.update(cx, |host, cx| {
                host.toggle_by_click(was_open, click_factory.as_ref(), window, cx);
            });
        })
        .child(trigger.open(was_open))
        .into_any_element()
}

fn wrap_popup_surface(
    popup: AnyElement,
    content_focus: &FocusHandle,
    overlay_closable: bool,
    host: &Entity<AnchoredHost>,
) -> AnyElement {
    let cancel_host = host.clone();
    let out_host = host.clone();

    div()
        .id("quiet-anchored-surface")
        .occlude()
        .tab_group()
        .track_focus(content_focus)
        .key_context("PopoverContent")
        .on_action(move |_: &Cancel, window, cx| {
            cx.stop_propagation();
            cancel_host.update(cx, |host, cx| host.dismiss(window, cx));
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(overlay_closable, |el| {
            el.on_mouse_down_out(move |_, _, cx| {
                out_host.update(cx, |host, cx| host.close(cx));
            })
        })
        .child(popup)
        .into_any_element()
}

fn position_popup(surface: AnyElement, bounds: Bounds<Pixels>, anchor: Anchor) -> AnyElement {
    let (placement, align) = placement_and_align(anchor);
    let positioned = Positioner::side(bounds)
        .placement(placement)
        .align(align)
        .offset(POPUP_OFFSET)
        .margin(WINDOW_MARGIN)
        .occlude()
        .child(surface);

    deferred(positioned)
        .with_priority(POPUP_PRIORITY)
        .into_any_element()
}

fn dismiss_weak(weak_host: &WeakEntity<AnchoredHost>, window: &mut Window, cx: &mut App) {
    if let Some(host) = weak_host.upgrade() {
        host.update(cx, |host, cx| host.dismiss(window, cx));
    }
}

fn placement_and_align(anchor: Anchor) -> (Placement, Align) {
    match anchor {
        Anchor::TopLeft => (Placement::Bottom, Align::Start),
        Anchor::TopCenter => (Placement::Bottom, Align::Center),
        Anchor::TopRight => (Placement::Bottom, Align::End),
        Anchor::BottomLeft => (Placement::Top, Align::Start),
        Anchor::BottomCenter => (Placement::Top, Align::Center),
        Anchor::BottomRight => (Placement::Top, Align::End),
        Anchor::LeftCenter => (Placement::Right, Align::Center),
        Anchor::RightCenter => (Placement::Left, Align::Center),
    }
}
