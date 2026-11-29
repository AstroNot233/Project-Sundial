// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop account service and its committed observations.

use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};

use axlauncher_event::{
    EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope, LifecyclePhase,
};
use axlauncher_storage::DataDir;
use uuid::Uuid;

use super::events::DesktopEvents;

pub use axlauncher_worker::DesktopAccounts;
pub use axlauncher_worker::accounts::{
    Account, AccountId, AccountKey, AccountSnapshot, Action, Change, ChoiceId, CommittedChange,
    LauncherAccount, LauncherId, Method, Persistence, Profile, Reply, SignInCommit,
};

/// An account root became available or committed a mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountEvent {
    RootAvailable { launcher: LauncherId },
    Changed(CommittedChange),
}

impl EventPayload for AccountEvent {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

/// Opens a handle for one data root. The worker resolves its own device user.
pub fn for_root(
    data: DataDir,
    events: &DesktopEvents,
    scope: AccountScope,
) -> Arc<DesktopAccounts> {
    let events = events.clone();
    let scope = scope.event_scope();
    let available = Mutex::new(false);
    DesktopAccounts::new(data, move |launcher, committed| {
        let mut available = available.lock().expect("account event scope");
        if !*available {
            let root = AccountEvent::RootAvailable { launcher };
            *available = events
                .publish(EventEnvelope::new(scope, EventOrigin::System, root))
                .is_some();
        }
        if let Some(committed) = committed {
            events.publish(EventEnvelope::new(
                scope,
                EventOrigin::User,
                AccountEvent::Changed(committed),
            ));
        }
    })
}

/// The process-local routing identity of one desktop account handle.
#[derive(Clone, Copy)]
pub struct AccountScope(Uuid);

impl Default for AccountScope {
    fn default() -> Self {
        Self(Uuid::new_v4())
    }
}

impl AccountScope {
    pub fn event_scope(self) -> EventScope {
        EventScope::Root(self.0)
    }
}
