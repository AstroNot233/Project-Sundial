// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Hands typed desktop events to the GPUI entity that owns their projection.

use std::{
    future::poll_fn,
    sync::{Arc, Mutex},
    time::Duration,
};

use axlauncher_core::desktop::events::{DesktopEvents, fatal_delivery};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventId, EventPayload,
    EventScope, PostHook, Registration, ScopedRegistration,
};
use axlauncher_ui::{AsyncApp, Context, Task, WeakEntity};
use tokio::sync::mpsc;

const MAX_WAITING: usize = 64;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(1);

pub(crate) struct EventSubscription {
    _task: Task<()>,
    _registration: ScopedRegistration,
    close: Box<dyn Fn()>,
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
            move |view, event, cx| apply(view, &event, cx),
            cx,
        )
    }

    pub(crate) fn from_channel<View: 'static, Message: Send + 'static>(
        (registration, updates): (ScopedRegistration, mpsc::Receiver<Message>),
        apply: impl Fn(&mut View, Message, &mut Context<'_, View>) + 'static,
        cx: &mut Context<'_, View>,
    ) -> Self {
        let updates = Arc::new(Mutex::new(updates));
        let incoming = updates.clone();
        let task = cx.spawn(async move |view, cx| project_events(view, cx, incoming, apply).await);
        let close = Box::new(move || close_inbox(&updates));
        Self {
            _task: task,
            _registration: registration,
            close,
        }
    }
}

impl Drop for EventSubscription {
    fn drop(&mut self) {
        // Native quit can wait for the bus before the foreground executor polls again.
        (self.close)();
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

/// Progress is best-effort; a slow view drops samples instead of aborting.
pub(crate) fn subscribe_lossy<E: EventPayload + Clone>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
) -> (ScopedRegistration, mpsc::Receiver<EventEnvelope<E>>) {
    subscribe_mapped_with(
        events,
        scope,
        label,
        |event| Some(event.clone()),
        Overflow::Lossy,
    )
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
                    overflow: Overflow::Fatal,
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
    subscribe_mapped_with(events, scope, label, project, Overflow::Fatal)
}

fn subscribe_mapped_with<E: EventPayload, Message: Send + 'static>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
    project: impl Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync + 'static,
    overflow: Overflow,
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
                    overflow,
                },
            ),
        )
        .expect("desktop view has one subscription for each event in its scope");
    (registration, receiver)
}

struct Forward<E, Message> {
    sender: mpsc::Sender<Message>,
    project: Box<dyn Fn(&EventEnvelope<E>) -> Option<Message> + Send + Sync>,
    overflow: Overflow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overflow {
    Fatal,
    Lossy,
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
        if full && self.overflow == Overflow::Fatal {
            fatal_delivery(
                event.metadata(),
                "the desktop view could not keep up with committed changes",
            );
        }
        Ok(())
    }
}
