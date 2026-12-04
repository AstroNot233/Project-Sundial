// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop account service and its committed observations.

use std::sync::Arc;
use std::{fmt, num::NonZeroU16};

use axlauncher_event::{
    EventCategory, EventOrigin, EventPayload, EventScope, LifecyclePhase, Reservation, ReserveError,
};
use axlauncher_network_spi::ServiceHost;
use axlauncher_observability::{TraceContext, instrument_result, metric};
use axlauncher_storage::{DataDir, DataPath};
use axlauncher_worker::{DesktopAccounts as Worker, ObserveCommit};
use uuid::Uuid;

use super::data::DataRoot;
use super::events::{DesktopEvents, RequestCompletion, RootEvents, RootScope, publish_reserved};

pub use axlauncher_network_spi::ServiceHost as SignInProxy;
pub use axlauncher_worker::accounts::{
    Account, AccountCommit, AccountId, AccountKey, AccountSnapshot, Action, Change, ChoiceId,
    CommittedChange, Identity, LauncherAccount, LauncherId, Method, Persistence, Profile, Reply,
    SelectionChange, SignInCommit,
};

/// Local launch identity for diagnostics; never contains a live access token.
#[derive(Clone)]
pub struct PreviewSession(pub(super) axlauncher_launch::plan::Session);

impl PreviewSession {
    pub fn offline(name: impl Into<String>) -> Self {
        Self(axlauncher_launch::plan::Session::offline(name.into()))
    }
}

/// The account worker committed a mutation before reading its next snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountCommitted(AccountCommit);

impl AccountCommitted {
    pub const fn commit(self) -> AccountCommit {
        self.0
    }
}

impl EventPayload for AccountCommitted {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Debug)]
pub enum AccountRequestError {
    Admission(ReserveError),
    Worker(String),
}

impl fmt::Display for AccountRequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(error) => error.fmt(formatter),
            Self::Worker(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for AccountRequestError {}

impl From<ReserveError> for AccountRequestError {
    fn from(error: ReserveError) -> Self {
        Self::Admission(error)
    }
}

/// One desktop handle to the account worker for the current OS user.
pub struct DesktopAccounts {
    worker: Worker,
    events: DesktopEvents,
    root: Arc<RootEvents>,
    session: Uuid,
}

/// The account lane for a data root. The device-user digest stays in the worker.
pub fn root_scope(root: &std::path::Path, events: &DesktopEvents) -> RootScope {
    events.root_events(root).scope()
}

/// A fresh handle keeps its session identity even across worker process reap and restart.
pub fn for_root(data: impl Into<DataRoot>, events: &DesktopEvents) -> Arc<DesktopAccounts> {
    let data = data.into().0;
    let root = events.root_events(data.path(DataPath::Root));
    Arc::new(DesktopAccounts {
        worker: Worker::new(data),
        events: events.clone(),
        root,
        session: Uuid::new_v4(),
    })
}

impl DesktopAccounts {
    pub fn preview(&self, account: &Account, proxy: Option<SignInProxy>) -> PreviewSession {
        PreviewSession(
            crate::launch_accounts::preview(account, &self.worker.data_dir())
                .with_fallen_proxy(proxy),
        )
    }

    pub fn data_dir(&self) -> DataDir {
        self.worker.data_dir()
    }

    pub fn update_paths(&self, data: &DataDir) {
        self.worker.update_paths(data);
    }

    pub fn update_root_paths(&self, data: &DataRoot) {
        self.update_paths(&data.0);
    }

    pub fn close(&self) {
        self.worker.close();
    }

    pub fn discard_choice(&self, choice: ChoiceId) {
        self.worker.discard_choice(choice);
    }

    pub async fn change(
        &self,
        change: Change,
    ) -> Result<(AccountSnapshot, Option<String>), AccountRequestError> {
        let metrics = self.events.metrics();
        metrics.counter(metric::ACCOUNT_REQUESTS).inc();
        let result = instrument_result(
            "account.change",
            TraceContext::root(),
            self.change_inner(change),
        )
        .await;
        if result.is_err() {
            metrics.counter(metric::ACCOUNT_FAILURES).inc();
        }
        result
    }

    async fn change_inner(
        &self,
        change: Change,
    ) -> Result<(AccountSnapshot, Option<String>), AccountRequestError> {
        let receipt = if matches!(change, Change::Read) {
            None
        } else {
            Some(self.commit_receipt().await?)
        };
        self.worker
            .change(change, receipt)
            .await
            .map_err(AccountRequestError::Worker)
    }

    pub async fn sign_in(
        &self,
        action: Action,
        commit: &SignInCommit,
        stage: impl FnMut(Reply),
    ) -> Result<Option<Reply>, AccountRequestError> {
        let metrics = self.events.metrics();
        metrics.counter(metric::ACCOUNT_REQUESTS).inc();
        let result = instrument_result(
            "account.sign_in",
            TraceContext::root(),
            self.sign_in_inner(action, commit, stage),
        )
        .await;
        if result.is_err() {
            metrics.counter(metric::ACCOUNT_FAILURES).inc();
        }
        result
    }

    async fn sign_in_inner(
        &self,
        action: Action,
        commit: &SignInCommit,
        stage: impl FnMut(Reply),
    ) -> Result<Option<Reply>, AccountRequestError> {
        if !commit.is_pending() {
            return Ok(None);
        }
        let receipt = tokio::select! {
            biased;
            () = commit.cancelled() => {
                if let Action::Choose { choice, .. } = action {
                    self.discard_choice(choice);
                }
                return Ok(None);
            }
            receipt = self.commit_receipt() => receipt?,
        };
        self.worker
            .sign_in(action, commit, receipt, stage)
            .await
            .map_err(AccountRequestError::Worker)
    }

    pub(super) async fn resolve(
        &self,
        key: AccountKey,
        proxy: Option<ServiceHost>,
    ) -> Result<Identity, String> {
        instrument_result("account.resolve", TraceContext::root(), async {
            self.worker.resolve(key, proxy).await
        })
        .await
    }

    pub fn session(&self) -> Uuid {
        self.session
    }

    pub fn root(&self) -> RootScope {
        self.root.scope()
    }

    async fn commit_receipt(&self) -> Result<ObserveCommit, ReserveError> {
        let scope = self.root().event_scope();
        let slot = self.events.reserve(scope)?;
        let order = self.events.order_account_commits(&self.root).await?;
        let metrics = self.events.metrics();
        Ok(Box::new(move |commit| {
            let event = slot.envelope(EventOrigin::User, AccountCommitted(commit), None);
            publish_reserved(slot, event);
            metrics.counter(metric::ACCOUNT_COMMITS).inc();
            drop(order);
        }))
    }
}

/// An accepted account snapshot changed the view within the current desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSessionApplied {
    RootChanged { root: RootScope },
    Snapshot { root: RootScope },
}

impl EventPayload for AccountSessionApplied {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// Tracks the last account root accepted into the view across service replacements.
#[derive(Default)]
pub struct AccountRootSession(Option<RootScope>);

impl AccountRootSession {
    pub fn reserve_snapshot(events: &DesktopEvents) -> Result<AccountSnapshotSlot, ReserveError> {
        Ok(AccountSnapshotSlot(events.try_reserve(EventScope::System)?))
    }
}

/// Capacity held while the view waits for a credential-free account snapshot.
pub struct AccountSnapshotSlot(Reservation);

impl AccountSnapshotSlot {
    pub fn applied(
        self,
        session: &mut AccountRootSession,
        root: RootScope,
        root_loaded: bool,
        changed: bool,
    ) {
        let change = if root_loaded && session.0 != Some(root) {
            session.0 = Some(root);
            AccountSessionApplied::RootChanged { root }
        } else if changed {
            AccountSessionApplied::Snapshot { root }
        } else {
            return;
        };
        let event = self.0.envelope(EventOrigin::System, change, None);
        publish_reserved(self.0, event);
    }
}

/// A desktop account request has finished and its caller can consume the result.
#[derive(Clone, Copy)]
pub struct AccountRequestSettled;

impl EventPayload for AccountRequestSettled {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl AccountRequestSettled {
    pub fn reserve(events: &DesktopEvents) -> Result<RequestCompletion<Self>, ReserveError> {
        RequestCompletion::reserve(events, Self)
    }
}

/// Account resolution finished and the matching account handle can load a fresh snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchAccountSettled(Uuid);

impl LaunchAccountSettled {
    pub const fn session(self) -> Uuid {
        self.0
    }
}

impl EventPayload for LaunchAccountSettled {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) async fn resolve_for_launch(
    service: &DesktopAccounts,
    resolve: impl Future<Output = Result<axlauncher_launch::plan::Session, String>>,
) -> Result<axlauncher_launch::plan::Session, AccountRequestError> {
    let scope = EventScope::System;
    let slot = service.events.reserve(scope)?;
    let result = resolve.await.map_err(AccountRequestError::Worker);
    let event = slot.envelope(
        EventOrigin::System,
        LaunchAccountSettled(service.session),
        None,
    );
    publish_reserved(slot, event);
    result
}
