// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applies account snapshots after the request's terminal event.

use axlauncher_core::desktop::accounts::{
    AccountRequestSettled, AccountSessionApplied, LaunchAccountSettled, root_scope,
};
use axlauncher_core::desktop::events::{DesktopEvents, RootScope};
use axlauncher_core::event::{EventEnvelope, EventScope};
use axlauncher_ui::{AppContext, Context, Task};

use super::{AccountRootSession, AccountSnapshot, AccountSnapshotSlot, AccountsPanel};
use crate::event_subscriptions::{EventSubscription, subscribe};
use crate::panel::RootView;

impl AccountsPanel {
    pub(super) fn run_account_task<T: Send + 'static>(
        &mut self,
        request: impl Future<Output = T> + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) -> Option<Task<T>> {
        let slot = self.check_admission(AccountRootSession::reserve_snapshot(&self.events), cx)?;
        let operation = self.check_admission(AccountRequestSettled::reserve(&self.events), cx)?;
        self.pending_snapshot = Some(slot);
        let (registration, mut settled) = subscribe(
            &self.events,
            operation.scope(),
            "account-request-settled",
            |_: &AccountRequestSettled| true,
        );
        let task = cx.background_spawn(operation.run(request));
        Some(cx.spawn(async move |_, _| {
            let _registration = registration;
            settled
                .recv()
                .await
                .expect("live account completion subscription");
            task.await
        }))
    }

    fn check_admission<T>(
        &mut self,
        result: Result<T, axlauncher_core::event::ReserveError>,
        cx: &mut Context<'_, Self>,
    ) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                None
            }
        }
    }
}

pub(super) fn accept_account_snapshot(
    next: Option<AccountSnapshot>,
    snapshot: &mut Option<AccountSnapshot>,
    session: &mut AccountRootSession,
    root: RootScope,
    root_loaded: bool,
    slot: AccountSnapshotSlot,
) {
    let Some(next) = next else { return };
    let changed = snapshot.as_ref() != Some(&next);
    *snapshot = Some(next);
    slot.applied(session, root, root_loaded, changed);
}

impl RootView {
    pub(in crate::panel) fn subscribe_to_accounts(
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
