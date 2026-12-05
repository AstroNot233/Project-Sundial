//! Ownership and selection in the current device user's account hierarchy.

use std::collections::HashSet;

use axlauncher_worker::accounts::LauncherAccount as LauncherSummary;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::launcher_account::LauncherAccount;
use super::launcher_file::{LAUNCHERS_SCHEMA_VERSION, LaunchersFile, StoredLauncher};
use super::{AccountError, AccountId, AccountKey, CredentialRef, LauncherId, McAccount};

const MAX_LAUNCHER_NAME_LENGTH: usize = 48;

#[derive(Default)]
pub(super) struct DeviceRootUser {
    launchers: Vec<LauncherAccount>,
    selected_launcher: Option<LauncherId>,
    selected_account: Option<AccountId>,
    retired_credentials: Vec<CredentialRef>,
    extra: Map<String, Value>,
    recovered: bool,
}

impl DeviceRootUser {
    pub(super) fn from_parts(
        launchers: Vec<(LauncherId, Option<String>, Map<String, Value>)>,
        selected_launcher: Option<LauncherId>,
        identities: Vec<(LauncherId, McAccount)>,
        selected_account: Option<String>,
        retired_credentials: Vec<CredentialRef>,
        extra: Map<String, Value>,
    ) -> Result<Self, AccountError> {
        let mut records = Vec::with_capacity(launchers.len());
        for (id, name, extra) in launchers {
            records.push(LauncherAccount::new(id, name, extra));
        }
        let mut recovered = false;
        let mut recovered_launcher = None;
        let mut seen = HashSet::new();
        for (launcher_id, account) in identities {
            let index = identity_slot(
                &mut records,
                &mut recovered,
                &mut recovered_launcher,
                launcher_id,
            );
            let launcher = &mut records[index];
            seen.insert(account.id)
                .then_some(())
                .ok_or(AccountError::InvalidHierarchy)?;
            launcher.mc_accounts.push(account);
        }
        let selected_launcher = selected_launcher
            .or(recovered_launcher)
            .or_else(|| records.first().map(LauncherAccount::id));
        let selected_account = match selected_account {
            Some(selected) => Some(
                seen.iter()
                    .find(|id| id.directory_id() == selected)
                    .copied()
                    .ok_or(AccountError::InvalidHierarchy)?,
            ),
            None => None,
        };
        Ok(Self {
            launchers: records,
            selected_launcher,
            selected_account,
            retired_credentials,
            extra,
            recovered,
        })
    }

    pub(super) fn ensure_local(&mut self) -> bool {
        let mut changed = std::mem::take(&mut self.recovered);
        if self.launchers.is_empty() {
            self.insert_launcher(None);
            changed = true;
        }
        if self.selected_launcher.is_none() {
            self.selected_launcher = self.launchers.first().map(LauncherAccount::id);
            changed = true;
        }
        changed
    }

    pub(super) fn validate(&self) -> Result<(), AccountError> {
        let mut launchers = HashSet::new();
        let mut accounts = HashSet::new();
        let mut credentials = HashSet::new();
        for launcher in &self.launchers {
            launchers
                .insert(launcher.id())
                .then_some(())
                .ok_or(AccountError::InvalidHierarchy)?;
            launcher.validate(&mut accounts, &mut credentials)?;
        }
        let anonymous_count = self
            .launchers
            .iter()
            .filter(|launcher| launcher.is_anonymous())
            .count();
        let selected_launcher = if launchers.is_empty() {
            self.selected_launcher.is_none()
        } else {
            anonymous_count == 1
                && self
                    .selected_launcher
                    .is_some_and(|id| launchers.contains(&id))
        };
        let selected_account = self
            .selected_account
            .is_none_or(|id| accounts.contains(&id));
        (selected_launcher && selected_account)
            .then_some(())
            .ok_or(AccountError::InvalidHierarchy)
    }

    pub(super) fn summaries(&self) -> Vec<LauncherSummary> {
        self.launchers
            .iter()
            .map(LauncherAccount::summary)
            .collect()
    }

    pub(super) fn active(&self) -> &LauncherAccount {
        self.launcher(
            self.selected_launcher
                .expect("initialized launcher selection"),
        )
        .expect("validated launcher selection")
    }

    pub(super) fn launchers(&self) -> impl ExactSizeIterator<Item = &LauncherAccount> {
        self.launchers.iter()
    }

    pub(super) fn launcher(&self, id: LauncherId) -> Result<&LauncherAccount, AccountError> {
        self.launchers
            .iter()
            .find(|launcher| launcher.id() == id)
            .ok_or(AccountError::MissingLauncher)
    }

    pub(super) fn launcher_mut(
        &mut self,
        id: LauncherId,
    ) -> Result<&mut LauncherAccount, AccountError> {
        self.launchers
            .iter_mut()
            .find(|launcher| launcher.id() == id)
            .ok_or(AccountError::MissingLauncher)
    }

    pub(super) fn create_launcher(&mut self, name: &str) -> Result<LauncherId, AccountError> {
        let name = name.trim();
        if !(1..=MAX_LAUNCHER_NAME_LENGTH).contains(&name.chars().count())
            || name.chars().any(char::is_control)
        {
            return Err(AccountError::InvalidLauncherName);
        }
        if self
            .launchers
            .iter()
            .any(|launcher| launcher.is_named(name))
        {
            return Err(AccountError::DuplicateLauncherName);
        }
        Ok(self.insert_launcher(Some(name.to_owned())))
    }

    fn insert_launcher(&mut self, name: Option<String>) -> LauncherId {
        let launcher = LauncherAccount::new(LauncherId::new(Uuid::new_v4()), name, Map::new());
        let id = launcher.id();
        self.selected_launcher = Some(id);
        self.launchers.push(launcher);
        id
    }

    pub(super) fn select_launcher(&mut self, id: LauncherId) -> Result<bool, AccountError> {
        self.launcher(id)?;
        let changed = self.selected_launcher != Some(id);
        self.selected_launcher = Some(id);
        Ok(changed)
    }

    pub(super) fn selected_account(&self) -> Option<AccountId> {
        self.selected_account
    }

    pub(super) fn active_selection(&self) -> Option<AccountId> {
        self.selected_account.filter(|id| {
            self.active()
                .mc_accounts
                .iter()
                .any(|account| account.id == *id)
        })
    }

    pub(super) fn launchers_file(&self) -> LaunchersFile {
        LaunchersFile {
            schema_version: LAUNCHERS_SCHEMA_VERSION,
            launchers: self
                .launchers
                .iter()
                .map(|launcher| StoredLauncher {
                    id: launcher.id(),
                    name: launcher.name().map(str::to_owned),
                    extra: launcher.extra().clone(),
                })
                .collect(),
            selected_launcher: self.selected_launcher,
            retired_credentials: self.retired_credentials.clone(),
            extra: self.extra.clone(),
        }
    }

    pub(super) fn account_ids(&self) -> impl Iterator<Item = AccountId> + '_ {
        self.launchers
            .iter()
            .flat_map(|launcher| launcher.accounts().map(McAccount::id))
    }

    pub(super) fn find(&self, key: AccountKey) -> Result<&McAccount, AccountError> {
        self.launcher(key.launcher())?.find(key.id())
    }

    pub(super) fn add_offline(
        &mut self,
        launcher: LauncherId,
        account: McAccount,
    ) -> Result<AccountId, AccountError> {
        self.reject_duplicate(launcher, account.id)?;
        let id = self.launcher_mut(launcher)?.add_offline(account)?;
        self.selected_account = Some(id);
        Ok(id)
    }

    pub(super) fn reject_duplicate(
        &self,
        launcher: LauncherId,
        id: AccountId,
    ) -> Result<(), AccountError> {
        let duplicate = self
            .launchers
            .iter()
            .any(|existing| existing.id() != launcher && existing.find(id).is_ok());
        (!duplicate).then_some(()).ok_or(AccountError::Duplicate)
    }

    pub(super) fn select(
        &mut self,
        launcher: LauncherId,
        id: Option<AccountId>,
    ) -> Result<bool, AccountError> {
        let launcher = self.launcher(launcher)?;
        if let Some(id) = id {
            launcher.find(id)?;
        }
        let changed = self.selected_account != id;
        self.selected_account = id;
        Ok(changed)
    }

    pub(super) fn remove(
        &mut self,
        key: AccountKey,
    ) -> Result<(Option<CredentialRef>, bool), AccountError> {
        let deselected = self.selected_account == Some(key.id());
        let credential = self.launcher_mut(key.launcher())?.remove(key.id())?;
        if deselected {
            self.selected_account = None;
        }
        self.retire(credential);
        Ok((credential, deselected))
    }

    pub(super) fn retire(&mut self, credential: impl IntoIterator<Item = CredentialRef>) {
        self.retired_credentials.extend(credential);
    }

    pub(super) fn remember(
        &mut self,
        launcher: LauncherId,
        mut account: McAccount,
        old: Option<CredentialRef>,
        fresh: Option<CredentialRef>,
    ) -> Result<Option<CredentialRef>, AccountError> {
        self.reject_duplicate(launcher, account.id)?;
        let credential = fresh.or(old);
        account.credential = credential;
        self.launcher_mut(launcher)?.remember(account.clone());
        self.selected_account = Some(account.id);
        if let Some(fresh) = fresh {
            self.retired_credentials
                .retain(|candidate| *candidate != fresh);
            self.retire(old);
        }
        Ok(credential)
    }

    pub(super) fn has_retired(&self) -> bool {
        !self.retired_credentials.is_empty()
    }

    pub(super) fn is_retired(&self, credential: CredentialRef) -> bool {
        self.retired_credentials.contains(&credential)
    }

    pub(super) fn prune_retired(&mut self, mut remove: impl FnMut(CredentialRef) -> bool) -> bool {
        let before = self.retired_credentials.len();
        let live: HashSet<_> = self
            .launchers
            .iter()
            .flat_map(LauncherAccount::credentials)
            .collect();
        self.retired_credentials
            .retain(|key| !live.contains(key) && !remove(*key));
        self.retired_credentials.len() != before
    }
}

fn identity_slot(
    records: &mut Vec<LauncherAccount>,
    recovered: &mut bool,
    recovered_launcher: &mut Option<LauncherId>,
    launcher_id: LauncherId,
) -> usize {
    if let Some(index) = records
        .iter()
        .position(|launcher| launcher.id() == launcher_id)
    {
        return index;
    }
    *recovered = true;
    let index = anonymous_launcher(records);
    *recovered_launcher = Some(records[index].id());
    index
}

fn anonymous_launcher(records: &mut Vec<LauncherAccount>) -> usize {
    records
        .iter()
        .position(|launcher| launcher.is_anonymous())
        .unwrap_or_else(|| {
            records.push(LauncherAccount::new(
                LauncherId::new(Uuid::new_v4()),
                None,
                Map::new(),
            ));
            records.len() - 1
        })
}
