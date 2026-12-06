// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! One device-user launcher and its Minecraft account list.

use std::collections::HashSet;

use axlauncher_worker::accounts::LauncherAccount as LauncherSummary;
use serde_json::{Map, Value};

use super::{AccountError, AccountId, CredentialRef, LauncherId, McAccount};

pub(super) struct LauncherAccount {
    id: LauncherId,
    name: Option<String>,
    pub(super) mc_accounts: Vec<McAccount>,
    extra: Map<String, Value>,
}

impl LauncherAccount {
    pub(super) fn new(id: LauncherId, name: Option<String>, extra: Map<String, Value>) -> Self {
        Self {
            id,
            name,
            mc_accounts: Vec::new(),
            extra,
        }
    }

    pub(super) fn id(&self) -> LauncherId {
        self.id
    }

    pub(super) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub(super) fn extra(&self) -> &Map<String, Value> {
        &self.extra
    }

    pub(super) fn is_anonymous(&self) -> bool {
        self.name.is_none()
    }

    pub(super) fn is_named(&self, name: &str) -> bool {
        self.name
            .as_ref()
            .is_some_and(|existing| existing.eq_ignore_ascii_case(name))
    }

    pub(super) fn summary(&self) -> LauncherSummary {
        LauncherSummary::new(self.id, self.name.clone())
    }

    pub(super) fn accounts(&self) -> impl ExactSizeIterator<Item = &McAccount> {
        self.mc_accounts.iter()
    }

    pub(super) fn credentials(&self) -> impl Iterator<Item = CredentialRef> + '_ {
        self.accounts().filter_map(|account| account.credential)
    }

    pub(super) fn validate(
        &self,
        accounts: &mut HashSet<AccountId>,
        credentials: &mut HashSet<CredentialRef>,
    ) -> Result<(), AccountError> {
        for account in self.accounts() {
            account
                .has_expected_provider()
                .then_some(())
                .ok_or(AccountError::InvalidServer)?;
            let unique = accounts.insert(account.id)
                && account.credential.is_none_or(|key| credentials.insert(key));
            unique.then_some(()).ok_or(AccountError::InvalidHierarchy)?;
        }
        Ok(())
    }

    pub(super) fn find(&self, id: AccountId) -> Result<&McAccount, AccountError> {
        self.mc_accounts
            .iter()
            .find(|account| account.id == id)
            .ok_or(AccountError::Missing)
    }

    pub(super) fn add_offline(&mut self, account: McAccount) -> Result<AccountId, AccountError> {
        if self.find(account.id).is_ok() {
            return Err(AccountError::Duplicate);
        }
        let id = account.id;
        self.mc_accounts.push(account);
        Ok(id)
    }

    pub(super) fn remove(&mut self, id: AccountId) -> Result<Option<CredentialRef>, AccountError> {
        let credential = self.find(id)?.credential;
        self.mc_accounts.retain(|account| account.id != id);
        Ok(credential)
    }

    pub(super) fn remember(&mut self, mut account: McAccount) {
        if let Some(index) = self
            .mc_accounts
            .iter()
            .position(|existing| existing.id == account.id)
        {
            account.credential = account
                .credential
                .or(self.mc_accounts.remove(index).credential);
        }
        self.mc_accounts.push(account);
    }
}
