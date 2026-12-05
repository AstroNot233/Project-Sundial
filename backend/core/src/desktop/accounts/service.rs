// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop account facade and its committed observations.

use std::sync::Arc;
use std::{fmt, num::NonZeroU16};

use axlauncher_event::{
    EventCategory, EventOrigin, EventPayload, EventScope, LifecyclePhase, Reservation, ReserveError,
};
use axlauncher_network_spi::ServiceHost;
use axlauncher_observability::{TraceContext, instrument_result, metric};
use axlauncher_storage::DataDir;
use axlauncher_worker::{
    DesktopAccounts as Worker, ObserveCommit,
    accounts::{Action, Identity, Reply},
};
use uuid::Uuid;

use super::data::DataRoot;
use super::events::{DesktopEvents, RequestCompletion, RootEvents, RootScope, publish_reserved};

pub use axlauncher_network_spi::ServiceHost as SignInProxy;
pub use axlauncher_worker::accounts::{
    Account, AccountCommit, AccountId, AccountKey, AccountSnapshot, Change, ChoiceId,
    CommittedChange, LauncherAccount, LauncherId, Method, Persistence, Profile, SelectionChange,
};
mod sign_in;
pub use sign_in::{SignInCommit, SignInOutcome, SignInRequest, SignInStage};

/// Local launch identity for diagnostics; never contains a live access token.
#[derive(Clone)]
#[cfg(feature = "dev-tools")]
pub struct PreviewSession(pub(super) axlauncher_launch::plan::Session);

#[cfg(feature = "dev-tools")]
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
    device: Arc<RootEvents>,
    session: Uuid,
}

/// The account lane for a data root. The device-user digest stays in the worker.
pub fn root_scope(root: &std::path::Path, events: &DesktopEvents) -> RootScope {
    events.root_events(root).scope()
}

/// A fresh handle keeps its session identity even across worker process reap and restart.
pub fn for_root(data: impl Into<DataRoot>, events: &DesktopEvents) -> Arc<DesktopAccounts> {
    let data = data.into().0;
    let root = events.root_events(data.layers().archive());
    let device = events.root_events(data.layers().device_user());
    Arc::new(DesktopAccounts {
        worker: Worker::new(data),
        events: events.clone(),
        root,
        device,
        session: Uuid::new_v4(),
    })
}

impl DesktopAccounts {
    fn commit_roots(&self, change: &Change) -> [&Arc<RootEvents>; 2] {
        match change {
            Change::Read | Change::Select { .. } => [&self.root, &self.root],
            Change::CreateLauncher { .. }
            | Change::SelectLauncher(_)
            | Change::AddOffline { .. }
            | Change::Remove(_) => [&self.root, &self.device],
        }
    }

    #[cfg(feature = "dev-tools")]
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
            let [first, second] = self.commit_roots(&change);
            Some(self.commit_receipt(first, second).await?)
        };
        self.worker
            .change(change, receipt)
            .await
            .map_err(AccountRequestError::Worker)
    }

    pub async fn sign_in(
        &self,
        request: SignInRequest,
        commit: &SignInCommit,
        stage: impl FnMut(SignInStage),
    ) -> Result<Option<SignInOutcome>, AccountRequestError> {
        let metrics = self.events.metrics();
        metrics.counter(metric::ACCOUNT_REQUESTS).inc();
        let result = instrument_result(
            "account.sign_in",
            TraceContext::root(),
            self.sign_in_inner(request.into(), commit, stage),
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
        mut stage: impl FnMut(SignInStage),
    ) -> Result<Option<SignInOutcome>, AccountRequestError> {
        if !commit.is_pending() {
            return Ok(None);
        }
        let roots = [&self.root, &self.device];
        let receipt = tokio::select! {
            biased;
            () = commit.0.cancelled() => {
                if let Action::Choose { choice, .. } = action {
                    self.discard_choice(choice);
                }
                return Ok(None);
            }
            receipt = self.commit_receipt(roots[0], roots[1]) => receipt?,
        };
        let reply = self
            .worker
            .sign_in(action, &commit.0, receipt, |reply| match reply {
                Reply::Saving => commit.0.confirm_commit(),
                Reply::Browser { url } => stage(SignInStage::Browser { url }),
                Reply::Device { url, code } => stage(SignInStage::Device { url, code }),
                _ => (),
            })
            .await
            .map_err(AccountRequestError::Worker)?;
        match reply {
            Some(Reply::Snapshot { snapshot, .. }) => Ok(Some(SignInOutcome::Saved(snapshot))),
            Some(Reply::Profiles { choice, profiles }) if commit.is_pending() => {
                Ok(Some(SignInOutcome::Profiles { choice, profiles }))
            }
            Some(Reply::Profiles { choice, .. }) => {
                self.discard_choice(choice);
                Ok(None)
            }
            None => Ok(None),
            _ => Err(AccountRequestError::Worker(
                "The account worker sent an invalid sign-in result.".into(),
            )),
        }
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

    pub fn device_root(&self) -> RootScope {
        self.device.scope()
    }

    async fn commit_receipt(
        &self,
        primary: &Arc<RootEvents>,
        shared: &Arc<RootEvents>,
    ) -> Result<ObserveCommit, ReserveError> {
        let scope = primary.scope().event_scope();
        let slot = self.events.reserve(scope)?;
        let shared_scope = shared.scope().event_scope();
        let shared_slot = self.events.reserve(shared_scope)?;
        let order = self.events.order_account_commits(primary).await?;
        let metrics = self.events.metrics();
        Ok(Box::new(move |commit| {
            let event = slot.envelope(EventOrigin::User, AccountCommitted(commit), None);
            publish_reserved(slot, event);
            publish_shared(shared_slot, shared_scope != scope, commit);
            metrics.counter(metric::ACCOUNT_COMMITS).inc();
            drop(order);
        }))
    }
}

fn publish_shared(slot: Reservation, shared: bool, commit: AccountCommit) {
    if !shared {
        drop(slot);
        return;
    }
    let event = slot.envelope(EventOrigin::User, AccountCommitted(commit), None);
    publish_reserved(slot, event);
}

/// An accepted account snapshot changed the view within the current desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountSessionApplied {
    RootChanged { root: RootScope, device: RootScope },
    Snapshot { root: RootScope, device: RootScope },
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
        device: RootScope,
        root_loaded: bool,
        changed: bool,
    ) {
        let change = if root_loaded && session.0 != Some(root) {
            session.0 = Some(root);
            AccountSessionApplied::RootChanged { root, device }
        } else if changed {
            AccountSessionApplied::Snapshot { root, device }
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
