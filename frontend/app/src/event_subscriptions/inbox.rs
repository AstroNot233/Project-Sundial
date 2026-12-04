// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Delivery plumbing for panel-scoped event subscriptions.

use std::sync::{Arc, Mutex};

use axlauncher_core::desktop::events::{
    DesktopEvents, EventId, EventPayload, EventScope, EventView, ScopedSubscription, UiDelivery,
};
use tokio::sync::{mpsc, watch};

const MAX_WAITING: usize = 64;

/// Serializes a post-hook delivery with the subscription's quit close.
///
/// A wake delivered while GPUI waits for quit futures can deadlock the test
/// scheduler: its blocking wait takes the random source before the scheduler
/// state, while a task scheduled from the event thread takes them in the
/// opposite order. Closing through the same gate means shutdown never observes
/// a delivery that wakes a foreground task after its inbox was closed.
#[derive(Default)]
pub(crate) struct DeliveryGate {
    closed: Mutex<bool>,
}

impl DeliveryGate {
    pub(crate) fn deliver(&self, deliver: impl FnOnce()) {
        let closed = self.closed.lock().expect("desktop event delivery gate");
        if !*closed {
            deliver();
        }
    }

    pub(crate) fn close(&self, close: impl FnOnce()) {
        let mut closed = self.closed.lock().expect("desktop event delivery gate");
        if *closed {
            return;
        }
        *closed = true;
        close();
    }
}

/// One subscription's inbox and the gate shared with its post-hook.
pub(crate) struct SubscriptionInbox<Message> {
    pub(crate) registration: ScopedSubscription,
    pub(crate) updates: mpsc::Receiver<Message>,
    pub(crate) gate: Arc<DeliveryGate>,
}

pub(crate) fn close_inbox<Message>(gate: &DeliveryGate, updates: &Mutex<mpsc::Receiver<Message>>) {
    gate.close(|| {
        let mut updates = updates.lock().expect("desktop event inbox");
        updates.close();
        while updates.try_recv().is_ok() {}
    });
}

pub(crate) fn close_latest(gate: &DeliveryGate, closed: &watch::Sender<bool>) {
    gate.close(|| {
        closed.send_replace(true);
    });
}

/// Receives only the newest progress sample; older samples are replaced.
pub(crate) struct LatestReceiver<T> {
    updates: watch::Receiver<Option<T>>,
    closed: watch::Receiver<bool>,
}

/// A latest-value subscription that keeps its registration and close sender alive.
pub(crate) struct LatestSubscription<T> {
    pub(crate) _registration: ScopedSubscription,
    pub(crate) updates: LatestReceiver<T>,
    pub(crate) closed: watch::Sender<bool>,
    pub(crate) gate: Arc<DeliveryGate>,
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
) -> SubscriptionInbox<EventView<E>> {
    subscribe_mapped(events, scope, label, move |event| {
        include(event.payload()).then(|| event.clone())
    })
}

/// Progress is best-effort; a slow view keeps only the newest sample.
pub(crate) fn subscribe_latest<E: EventPayload + Clone>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
) -> LatestSubscription<EventView<E>> {
    let (sender, receiver) = watch::channel(None);
    let (closed, close) = watch::channel(false);
    let gate = Arc::new(DeliveryGate::default());
    let delivery = Arc::clone(&gate);
    let registration = events
        .subscribe(scope, label, move |event| {
            let mut status = UiDelivery::Skipped;
            delivery.deliver(|| {
                sender.send_replace(Some(event));
                status = UiDelivery::Latest;
            });
            status
        })
        .expect("one latest subscription for each event in a panel scope");
    LatestSubscription {
        _registration: registration,
        updates: LatestReceiver {
            updates: receiver,
            closed: close,
        },
        closed,
        gate,
    }
}

/// Observes only the event published from one reservation.
pub(crate) fn subscribe_event<E: EventPayload + Clone>(
    events: &DesktopEvents,
    event: EventId,
    label: &'static str,
) -> (ScopedSubscription, mpsc::Receiver<EventView<E>>) {
    let (sender, receiver) = mpsc::channel(1);
    let registration = events
        .subscribe_terminal(event, label, move |event| forward(&sender, event))
        .expect("one subscription for each reserved desktop event");
    (registration, receiver)
}

pub(crate) fn subscribe_mapped<E: EventPayload + Clone, Message: Send + 'static>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
    project: impl Fn(&EventView<E>) -> Option<Message> + Send + Sync + 'static,
) -> SubscriptionInbox<Message> {
    let (sender, receiver) = mpsc::channel(MAX_WAITING);
    let gate = Arc::new(DeliveryGate::default());
    let delivery = Arc::clone(&gate);
    let registration = events
        .subscribe(scope, label, move |event| {
            send_gated(&delivery, &sender, || project(&event))
        })
        .expect("desktop view has one subscription for each event in its scope");
    SubscriptionInbox {
        registration,
        updates: receiver,
        gate,
    }
}

fn send_gated<Message>(
    gate: &DeliveryGate,
    sender: &mpsc::Sender<Message>,
    project: impl FnOnce() -> Option<Message>,
) -> UiDelivery {
    let mut status = UiDelivery::Skipped;
    gate.deliver(|| {
        if let Some(message) = project() {
            status = forward(sender, message);
        }
    });
    status
}

fn forward<Message>(sender: &mpsc::Sender<Message>, message: Message) -> UiDelivery {
    match sender.try_send(message) {
        Ok(()) => UiDelivery::Delivered,
        Err(mpsc::error::TrySendError::Full(_)) => UiDelivery::Full,
        Err(mpsc::error::TrySendError::Closed(_)) => UiDelivery::Closed,
    }
}
