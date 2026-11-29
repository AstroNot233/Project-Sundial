// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applies account snapshots after the request's terminal event.

use axlauncher_core::desktop::accounts::{AccountOperation, AccountRequestSettled};
use axlauncher_core::desktop::events::RootScope;
use axlauncher_ui::{AppContext, Context, Task};

use super::{AccountRootSession, AccountSnapshot, AccountSnapshotSlot, AccountsPanel};
use crate::panel::event_updates::subscribe;

pub(super) type AccountTask<T> = Task<(T, AccountSnapshotSlot)>;

impl AccountsPanel {
    pub(super) fn run_account_task<T: Send + 'static>(
        &mut self,
        request: impl Future<Output = T> + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) -> Option<AccountTask<T>> {
        let slot = self.check_admission(AccountRootSession::reserve_snapshot(&self.events), cx)?;
        let operation = self.check_admission(AccountOperation::reserve(&self.events), cx)?;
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
            (task.await, slot)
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
