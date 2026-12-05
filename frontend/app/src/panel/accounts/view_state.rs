// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applies account snapshots after the request's terminal event.

use axlauncher_core::desktop::accounts::{
    AccountRequestSettled, AccountSessionApplied, LaunchAccountSettled, root_scope,
};
use axlauncher_core::desktop::events::{EventScope, EventView, ReserveError, RootScope};
use axlauncher_ui::{AppContext, Context, Task};

use super::{AccountRootSession, AccountSnapshot, AccountSnapshotSlot, AccountsPanel};
use crate::event_subscriptions::subscribe_event;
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
        let (registration, mut settled) = subscribe_event::<AccountRequestSettled>(
            &self.events,
            operation.id(),
            "account-request-settled",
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
        result: Result<T, ReserveError>,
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
    device: RootScope,
    root_loaded: bool,
    slot: AccountSnapshotSlot,
) {
    let Some(next) = next else { return };
    let changed = snapshot.as_ref() != Some(&next);
    *snapshot = Some(next);
    slot.applied(session, root, device, root_loaded, changed);
}

impl RootView {
    pub(in crate::panel) fn bind_account_events(&mut self, cx: &mut Context<'_, Self>) {
        self.account_events.reset();
        self.account_events.rebind(EventScope::System);
        let events = self.events.clone();
        self.account_events
            .subscribe(&events, "account-view-applied", Self::account_applied, cx);
        self.account_events.subscribe(
            &events,
            "launch-account-settled",
            Self::launch_account_settled,
            cx,
        );
    }

    fn account_applied(
        &mut self,
        event: &EventView<AccountSessionApplied>,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .paths
            .as_ref()
            .is_some_and(|paths| account_event_matches(*event.payload(), paths, &self.events))
        {
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
            cx.notify();
        }
    }

    fn launch_account_settled(
        &mut self,
        event: &EventView<LaunchAccountSettled>,
        cx: &mut Context<'_, Self>,
    ) {
        self.accounts.update(cx, |accounts, cx| {
            accounts.sync_launch_accounts(*event.payload(), cx)
        });
    }
}

pub(super) fn account_event_matches(
    event: AccountSessionApplied,
    paths: &axlauncher_core::desktop::data::DataRoot,
    events: &axlauncher_core::desktop::events::DesktopEvents,
) -> bool {
    let (AccountSessionApplied::RootChanged { root, device }
    | AccountSessionApplied::Snapshot { root, device }) = event;
    root == root_scope(paths.archive_root(), events)
        || device == root_scope(paths.device_root(), events)
}
