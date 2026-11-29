// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Hands typed desktop events to the GPUI entity that owns their projection.

use std::time::Duration;

use axlauncher_core::desktop::accounts::{AccountSessionApplied, LaunchAccountSettled, root_scope};
use axlauncher_core::desktop::events::{DesktopEvents, fatal_delivery};
use axlauncher_core::event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventPayload, EventScope,
    PostHook, Registration, ScopedRegistration,
};
use axlauncher_ui::{AsyncApp, Context, Task, WeakEntity};
use tokio::sync::mpsc;

use super::RootView;

pub(super) struct EventSubscription {
    _task: Task<()>,
    _registration: ScopedRegistration,
}

impl EventSubscription {
    pub(super) fn new<E: EventPayload + Copy>(
        events: &DesktopEvents,
        scope: EventScope,
        label: &'static str,
        apply: fn(&mut RootView, &EventEnvelope<E>, &mut Context<'_, RootView>),
        cx: &mut Context<'_, RootView>,
    ) -> Self {
        let (registration, updates) = subscribe(events, scope, label, |_| true);
        let task = cx.spawn(async move |view, cx| project_events(view, cx, updates, apply).await);
        Self {
            _task: task,
            _registration: registration,
        }
    }
}

async fn project_events<E: EventPayload + Copy>(
    view: WeakEntity<RootView>,
    cx: &mut AsyncApp,
    mut updates: mpsc::Receiver<EventEnvelope<E>>,
    apply: fn(&mut RootView, &EventEnvelope<E>, &mut Context<'_, RootView>),
) {
    while let Some(event) = updates.recv().await {
        if view.update(cx, |view, cx| apply(view, &event, cx)).is_err() {
            return;
        }
    }
}

pub(crate) fn subscribe<E: EventPayload + Copy>(
    events: &DesktopEvents,
    scope: EventScope,
    label: &'static str,
    include: fn(&E) -> bool,
) -> (ScopedRegistration, mpsc::Receiver<EventEnvelope<E>>) {
    const MAX_WAITING: usize = 64;
    const CALLBACK_TIMEOUT: Duration = Duration::from_secs(1);
    let (sender, receiver) = mpsc::channel(MAX_WAITING);
    let registration = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new(label, 0, CALLBACK_TIMEOUT),
                Forward { sender, include },
            ),
        )
        .expect("desktop view has one subscription for each event in its scope");
    (registration, receiver)
}

struct Forward<E> {
    sender: mpsc::Sender<EventEnvelope<E>>,
    include: fn(&E) -> bool,
}

impl<E: EventPayload + Copy> PostHook<E> for Forward<E> {
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        if (self.include)(event.payload())
            && let Err(mpsc::error::TrySendError::Full(_)) = self.sender.try_send(event.clone())
        {
            fatal_delivery(
                event.metadata(),
                "the desktop view could not keep up with committed changes",
            );
        }
        Ok(())
    }
}

impl RootView {
    pub(super) fn subscribe_to_accounts(
        events: &DesktopEvents,
        cx: &mut Context<'_, Self>,
    ) -> [EventSubscription; 2] {
        [
            EventSubscription::new(
                events,
                EventScope::System,
                "account-view-applied",
                Self::account_applied,
                cx,
            ),
            EventSubscription::new(
                events,
                EventScope::System,
                "launch-account-settled",
                Self::launch_account_settled,
                cx,
            ),
        ]
    }

    fn account_applied(
        &mut self,
        event: &EventEnvelope<AccountSessionApplied>,
        cx: &mut Context<'_, Self>,
    ) {
        let (AccountSessionApplied::RootChanged { root }
        | AccountSessionApplied::Snapshot { root }) = *event.payload();
        if self
            .paths
            .as_ref()
            .is_some_and(|paths| root == root_scope(paths, &self.events))
        {
            self.invalidate_inspection();
            cx.notify();
        }
    }

    fn launch_account_settled(
        &mut self,
        event: &EventEnvelope<LaunchAccountSettled>,
        cx: &mut Context<'_, Self>,
    ) {
        self.accounts.update(cx, |accounts, cx| {
            accounts.sync_launch_accounts(*event.payload(), cx)
        });
    }
}
