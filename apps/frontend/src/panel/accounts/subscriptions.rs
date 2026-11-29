// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Account commit observations bound to the panel's data root.

use axlauncher_core::desktop::accounts::AccountCommitted;
use axlauncher_core::event::EventEnvelope;
use axlauncher_ui::Context;

use super::AccountsPanel;

impl AccountsPanel {
    pub(super) fn bind_account_events(&mut self, cx: &mut Context<'_, Self>) {
        let Some(service) = self.service.clone() else {
            self.subscriptions.reset();
            return;
        };
        if !self.subscriptions.rebind(service.root().event_scope()) {
            return;
        }
        let events = self.events.clone();
        self.subscriptions.subscribe_latest(
            &events,
            "account-committed",
            Self::account_committed,
            cx,
        );
    }

    fn account_committed(
        &mut self,
        _: &EventEnvelope<AccountCommitted>,
        cx: &mut Context<'_, Self>,
    ) {
        cx.notify();
    }
}
