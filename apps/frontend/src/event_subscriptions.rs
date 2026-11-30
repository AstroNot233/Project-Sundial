// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Hands typed desktop events to the GPUI entity that owns their projection.
//!
//! A panel owns one [`PanelSubscriptions`] value. Dropping the panel drops
//! every subscription, and rebinding to a new scope drops the old generation
//! before the new one starts. Progress uses a latest-value mailbox so a slow
//! panel coalesces samples instead of growing a queue; committed state keeps
//! its order and terminals use a separate reliable channel.

use std::{
    future::{poll_fn, ready},
    sync::{Arc, Mutex},
};

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::event::{EventEnvelope, EventPayload, EventScope, ScopedRegistration};
use axlauncher_ui::{AsyncApp, Context, Subscription, Task, WeakEntity};
use tokio::sync::mpsc;

mod inbox;

#[cfg(test)]
pub(crate) use inbox::DeliveryGate;
pub(crate) use inbox::{
    LatestReceiver, LatestSubscription, SubscriptionInbox, close_inbox, close_latest, subscribe,
    subscribe_event, subscribe_latest, subscribe_mapped,
};

/// Subscriptions owned by one panel or entity lifetime.
///
/// The panel subscribes while it is constructed or its scope changes, never
/// from `render`. Labels make repeated binding idempotent.
#[derive(Default)]
pub(crate) struct PanelSubscriptions {
    scope: Option<EventScope>,
    subscriptions: Vec<EventSubscription>,
}

impl PanelSubscriptions {
    pub(crate) fn new(scope: EventScope) -> Self {
        Self {
            scope: Some(scope),
            subscriptions: Vec::new(),
        }
    }

    /// Drops the previous generation when the panel's scope changed.
    pub(crate) fn rebind(&mut self, scope: EventScope) -> bool {
        if self.scope == Some(scope) {
            return false;
        }
        self.scope = Some(scope);
        self.subscriptions.clear();
        true
    }

    /// Cancels every subscription before the panel starts a new generation.
    pub(crate) fn reset(&mut self) {
        self.scope = None;
        self.subscriptions.clear();
    }

    pub(crate) fn subscribe<View: 'static, E: EventPayload + Clone>(
        &mut self,
        events: &DesktopEvents,
        label: &'static str,
        apply: fn(&mut View, &EventEnvelope<E>, &mut Context<'_, View>),
        cx: &mut Context<'_, View>,
    ) -> bool {
        let scope = self.bound_scope();
        if self.contains(label) {
            return false;
        }
        let subscription = EventSubscription::new(events, scope, label, apply, cx);
        self.subscriptions.push(subscription);
        true
    }

    /// Subscribes to a repeating state that the panel can apply as latest only.
    pub(crate) fn subscribe_latest<View: 'static, E: EventPayload + Clone>(
        &mut self,
        events: &DesktopEvents,
        label: &'static str,
        apply: fn(&mut View, &EventEnvelope<E>, &mut Context<'_, View>),
        cx: &mut Context<'_, View>,
    ) -> bool {
        let scope = self.bound_scope();
        if self.contains(label) {
            return false;
        }
        let subscription = EventSubscription::latest(events, scope, label, apply, cx);
        self.subscriptions.push(subscription);
        true
    }

    pub(crate) fn subscribe_mapped<View: 'static, E: EventPayload, Message: Send + 'static>(
        &mut self,
        events: &DesktopEvents,
        label: &'static str,
        project: impl Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync + 'static,
        apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
        cx: &mut Context<'_, View>,
    ) -> bool {
        let scope = self.bound_scope();
        if self.contains(label) {
            return false;
        }
        let subscription = EventSubscription::from_channel(
            subscribe_mapped(events, scope, label, project),
            label,
            apply,
            cx,
        );
        self.subscriptions.push(subscription);
        true
    }

    fn bound_scope(&self) -> EventScope {
        self.scope.expect("panel subscription has a bound scope")
    }

    fn contains(&self, label: &'static str) -> bool {
        self.subscriptions
            .iter()
            .any(|subscription| subscription.label == label)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.subscriptions.len()
    }
}

pub(crate) struct EventSubscription {
    registration: Option<ScopedRegistration>,
    task: Option<Task<()>>,
    label: &'static str,
    close: Option<Arc<dyn Fn()>>,
    quit: Option<Subscription>,
}

impl EventSubscription {
    pub(crate) fn new<View: 'static, E: EventPayload + Clone>(
        events: &DesktopEvents,
        scope: EventScope,
        label: &'static str,
        apply: fn(&mut View, &EventEnvelope<E>, &mut Context<'_, View>),
        cx: &mut Context<'_, View>,
    ) -> Self {
        Self::from_channel(
            subscribe(events, scope, label, |_| true),
            label,
            move |view, event, cx| apply(view, &event, cx),
            cx,
        )
    }

    pub(crate) fn latest<View: 'static, E: EventPayload + Clone>(
        events: &DesktopEvents,
        scope: EventScope,
        label: &'static str,
        apply: fn(&mut View, &EventEnvelope<E>, &mut Context<'_, View>),
        cx: &mut Context<'_, View>,
    ) -> Self {
        let LatestSubscription {
            _registration,
            updates,
            closed,
            gate,
        } = subscribe_latest(events, scope, label);
        Self::from_latest_channel(
            (_registration, updates),
            label,
            Box::new(move || close_latest(&gate, &closed)),
            move |view, event, cx| apply(view, &event, cx),
            cx,
        )
    }

    pub(crate) fn from_channel<View: 'static, Message: Send + 'static>(
        SubscriptionInbox {
            registration,
            updates,
            gate,
        }: SubscriptionInbox<Message>,
        label: &'static str,
        apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
        cx: &mut Context<'_, View>,
    ) -> Self {
        let updates = Arc::new(Mutex::new(updates));
        let incoming = Arc::clone(&updates);
        let task = cx.spawn(async move |view, cx| {
            project_events(view, cx, incoming, apply).await;
        });
        let close: Arc<dyn Fn()> = Arc::new(move || close_inbox(&gate, &updates));
        let quit = Self::close_on_quit(cx, &close);
        Self::owned(registration, task, label, Some(close), quit)
    }

    fn from_latest_channel<View: 'static, Message: Clone + Send + Sync + 'static>(
        (registration, updates): (ScopedRegistration, LatestReceiver<Message>),
        label: &'static str,
        close: Box<dyn Fn()>,
        apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
        cx: &mut Context<'_, View>,
    ) -> Self {
        let task = cx.spawn(async move |view, cx| {
            project_latest(view, cx, updates, apply).await;
        });
        let close: Arc<dyn Fn()> = Arc::from(close);
        let quit = Self::close_on_quit(cx, &close);
        Self::owned(registration, task, label, Some(close), quit)
    }

    fn owned(
        registration: ScopedRegistration,
        task: Task<()>,
        label: &'static str,
        close: Option<Arc<dyn Fn()>>,
        quit: Subscription,
    ) -> Self {
        Self {
            registration: Some(registration),
            task: Some(task),
            label,
            close,
            quit: Some(quit),
        }
    }

    /// Releases queued values before the desktop bus starts draining at quit,
    /// even if the entity's own release is still pending.
    fn close_on_quit<View: 'static>(
        cx: &mut Context<'_, View>,
        close: &Arc<dyn Fn()>,
    ) -> Subscription {
        let close = Arc::clone(close);
        cx.on_app_quit(move |_, _| {
            close();
            ready(())
        })
    }
}

impl Drop for EventSubscription {
    fn drop(&mut self) {
        if let Some(close) = self.close.take() {
            close();
        }
        self.quit.take();
        // Remove the registration before stopping the projection task so no
        // post-hook can observe a half-live subscription.
        self.registration.take();
        self.task.take();
    }
}

async fn project_events<View: 'static, Message: Send + 'static>(
    view: WeakEntity<View>,
    cx: &mut AsyncApp,
    updates: Arc<Mutex<mpsc::Receiver<Message>>>,
    apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
) {
    while let Some(event) =
        poll_fn(|cx| updates.lock().expect("desktop event inbox").poll_recv(cx)).await
    {
        if view.update(cx, |view, cx| apply(view, event, cx)).is_err() {
            return;
        }
    }
}

async fn project_latest<View: 'static, Message: Clone + Send + Sync + 'static>(
    view: WeakEntity<View>,
    cx: &mut AsyncApp,
    mut updates: LatestReceiver<Message>,
    apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
) {
    while updates.changed().await {
        let Some(event) = updates.latest() else {
            continue;
        };
        if view.update(cx, |view, cx| apply(view, event, cx)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/event_subscriptions.rs"]
mod tests;
