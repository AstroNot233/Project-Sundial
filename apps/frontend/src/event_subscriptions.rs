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
    time::Duration,
};

use axlauncher_core::desktop::events::{DesktopEvents, fatal_delivery};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventId, EventPayload,
    EventScope, PostHook, Registration, ScopedRegistration,
};
use axlauncher_ui::{AsyncApp, Context, Subscription, Task, WeakEntity};
use tokio::sync::{mpsc, watch};

const MAX_WAITING: usize = 64;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(1);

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
        } = subscribe_latest(events, scope, label);
        Self::from_latest_channel(
            (_registration, updates),
            label,
            Box::new(move || {
                closed.send_replace(true);
            }),
            move |view, event, cx| apply(view, &event, cx),
            cx,
        )
    }

    pub(crate) fn from_channel<View: 'static, Message: Send + 'static>(
        (registration, updates): (ScopedRegistration, mpsc::Receiver<Message>),
        label: &'static str,
        apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
        cx: &mut Context<'_, View>,
    ) -> Self {
        let updates = Arc::new(Mutex::new(updates));
        let incoming = Arc::clone(&updates);
        let task = cx.spawn(async move |view, cx| {
            project_events(view, cx, incoming, apply).await;
        });
        let close: Arc<dyn Fn()> = Arc::new(move || close_inbox(&updates));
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

fn close_inbox<Message>(updates: &Mutex<mpsc::Receiver<Message>>) {
    let mut updates = updates.lock().expect("desktop event inbox");
    updates.close();
    while updates.try_recv().is_ok() {}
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

/// Receives only the newest progress sample; older samples are replaced.
pub(crate) struct LatestReceiver<T> {
    updates: watch::Receiver<Option<T>>,
    closed: watch::Receiver<bool>,
}

/// A latest-value subscription that keeps its registration and close sender alive.
pub(crate) struct LatestSubscription<T> {
    _registration: ScopedRegistration,
    updates: LatestReceiver<T>,
    closed: watch::Sender<bool>,
}

impl<T: Clone> LatestSubscription<T> {
    pub(crate) async fn changed(&mut self) -> bool {
        self.updates.changed().await
    }

    pub(crate) fn latest(&mut self) -> Option<T> {
        self.updates.latest()
    }

    pub(crate) fn try_latest(&mut self) -> Option<T> {
        self.updates.try_latest()
    }
}

impl<T: Clone> LatestReceiver<T> {
    pub(crate) async fn changed(&mut self) -> bool {
        tokio::select! {
            changed = self.updates.changed() => changed.is_ok(),
            _ = self.closed.changed() => false,
        }
    }

    pub(crate) fn latest(&mut self) -> Option<T> {
        self.updates.borrow_and_update().clone()
    }

    pub(crate) fn try_latest(&mut self) -> Option<T> {
        if !self.updates.has_changed().unwrap_or(false) {
            return None;
        }
        self.latest()
    }

    #[cfg(test)]
    pub(crate) fn from_receiver(updates: watch::Receiver<Option<T>>) -> Self {
        let (_sender, closed) = watch::channel(false);
        Self { updates, closed }
    }
}

pub(crate) fn subscribe<E: EventPayload + Clone>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
    include: fn(&E) -> bool,
) -> (ScopedRegistration, mpsc::Receiver<EventEnvelope<E>>) {
    subscribe_mapped(events, scope, label, move |event| {
        include(event.payload()).then(|| event.clone())
    })
}

/// Progress is best-effort; a slow view keeps only the newest sample.
pub(crate) fn subscribe_latest<E: EventPayload + Clone>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
) -> LatestSubscription<EventEnvelope<E>> {
    let (sender, receiver) = watch::channel(None);
    let (closed, close) = watch::channel(false);
    let registration = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new(label, 0, CALLBACK_TIMEOUT),
                Latest {
                    sender,
                    project: Box::new(|event: &EventEnvelope<E>| Some(event.clone())),
                },
            ),
        )
        .expect("one latest subscription for each event in a panel scope");
    LatestSubscription {
        _registration: registration,
        updates: LatestReceiver {
            updates: receiver,
            closed: close,
        },
        closed,
    }
}

/// Observes only the event published from one reservation.
pub(crate) fn subscribe_event<E: EventPayload + Clone>(
    events: &DesktopEvents,
    event: EventId,
    label: &'static str,
) -> (ScopedRegistration, mpsc::Receiver<EventEnvelope<E>>) {
    subscribe_event_mapped(events, event, label, |event| Some(event.clone()))
}

fn subscribe_event_mapped<E: EventPayload + Clone, Message: Send + 'static>(
    events: &DesktopEvents,
    event: EventId,
    label: &'static str,
    project: impl Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync + 'static,
) -> (ScopedRegistration, mpsc::Receiver<Message>) {
    let (sender, receiver) = mpsc::channel(1);
    let registration = events
        .register_event(
            event,
            Registration::post_hook(
                CallbackOptions::new(label, 0, CALLBACK_TIMEOUT),
                Forward {
                    sender,
                    project: Box::new(project),
                },
            ),
        )
        .expect("one subscription for each reserved desktop event");
    (registration, receiver)
}

pub(crate) fn subscribe_mapped<E: EventPayload, Message: Send + 'static>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
    project: impl Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync + 'static,
) -> (ScopedRegistration, mpsc::Receiver<Message>) {
    let (sender, receiver) = mpsc::channel(MAX_WAITING);
    let registration = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new(label, 0, CALLBACK_TIMEOUT),
                Forward {
                    sender,
                    project: Box::new(project),
                },
            ),
        )
        .expect("desktop view has one subscription for each event in its scope");
    (registration, receiver)
}

struct Forward<E, Message> {
    sender: mpsc::Sender<Message>,
    project: Box<dyn Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync>,
}

impl<E: EventPayload, Message: Send + 'static> PostHook<E> for Forward<E, Message> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let Some(projected) = (self.project)(event) else {
            return Ok(());
        };
        let full = matches!(
            self.sender.try_send(projected),
            Err(mpsc::error::TrySendError::Full(_))
        );
        if full {
            fatal_delivery(
                event.metadata(),
                "the desktop view could not keep up with committed changes",
            );
        }
        Ok(())
    }
}

struct Latest<E, Message> {
    sender: watch::Sender<Option<Message>>,
    project: Box<dyn Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync>,
}

impl<E: EventPayload, Message: Send + Sync + 'static> PostHook<E> for Latest<E, Message> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        if let Some(projected) = (self.project)(event) {
            self.sender.send_replace(Some(projected));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/event_subscriptions.rs"]
mod tests;
