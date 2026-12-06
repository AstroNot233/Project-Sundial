//! Account documents spread across the L1 launcher directory, the L2 archive
//! selection and one L3 identity file per Minecraft account.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Document, ManagedFile, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::account_documents::{
    ArchiveSelection, IDENTITY_SCHEMA_VERSION, IdentityFile, PREFERENCES_SCHEMA_VERSION,
    read_archive, read_identities, read_launchers,
};
use super::hierarchy::DeviceRootUser;
use super::launcher_account::LauncherAccount;
use super::{AccountError, AccountId, AccountKey, CredentialRef, LauncherId, McAccount};

pub(super) struct AccountFile {
    data: DataDir,
    principal: String,
}

impl AccountFile {
    pub(super) fn new(data: DataDir, principal: String) -> Self {
        Self { data, principal }
    }

    fn launchers_path(&self) -> PathBuf {
        Document::Launchers.path(self.data.layers().device_user())
    }

    fn archive_root(&self) -> &Path {
        self.data.layers().archive()
    }

    fn account_root(&self, id: AccountId) -> PathBuf {
        ManagedFile::AccountRoot(&id.directory_id()).path(self.archive_root())
    }

    fn archive_id(&self) -> Result<String, AccountError> {
        read_archive(self.archive_root()).map(|archive| archive.archive_id)
    }

    pub(super) fn credential_key(&self, reference: CredentialRef) -> Result<String, AccountError> {
        Ok(format!(
            "{}:{}:{}",
            self.principal,
            self.archive_id()?,
            reference.key
        ))
    }

    pub(super) fn read(&self) -> Result<DeviceRootUser, AccountError> {
        Ok(self.lock()?.root)
    }

    pub(super) fn update<T>(
        &self,
        change: impl FnOnce(&mut DeviceRootUser) -> Result<T, AccountError>,
    ) -> Result<T, AccountError> {
        self.lock()?.update(change)
    }

    pub(super) fn lock(&self) -> Result<Transaction<'_>, AccountError> {
        let launchers_path = self.launchers_path();
        let launcher_lock = Document::Launchers
            .lock(self.data.layers().device_user())
            .map_err(|error| AccountError::Write(error.into()))?;
        let archive_lock = Document::Archive
            .lock(self.archive_root())
            .map_err(|error| AccountError::Write(error.into()))?;
        let launchers = read_launchers(&launchers_path)?;
        let archive = read_archive(self.archive_root())?;
        let mut identities = read_identities(self.archive_root())?;
        let identity_extra = identities
            .iter()
            .map(|record| (record.account.id(), record.extra.clone()))
            .collect();
        let selected_account = archive.selected_account.clone();
        let mut root = DeviceRootUser::from_parts(
            launchers
                .launchers
                .into_iter()
                .map(|launcher| (launcher.id, launcher.name, launcher.extra))
                .collect(),
            launchers.selected_launcher,
            identities
                .drain(..)
                .map(|record| (record.launcher, record.account))
                .collect(),
            selected_account,
            launchers.retired_credentials,
            launchers.extra,
        )?;
        root.validate()?;
        let initialized = root.ensure_local();
        let mut transaction = Transaction {
            owner: self,
            _lock: launcher_lock,
            _archive_lock: archive_lock,
            archive,
            root,
            removed: Vec::new(),
            identity_extra,
        };
        if initialized {
            transaction.save()?;
        }
        Ok(transaction)
    }
}

pub(super) struct Transaction<'file> {
    owner: &'file AccountFile,
    _lock: File,
    _archive_lock: File,
    archive: ArchiveSelection,
    root: DeviceRootUser,
    removed: Vec<AccountId>,
    identity_extra: std::collections::HashMap<AccountId, Map<String, Value>>,
}

impl Transaction<'_> {
    pub(super) fn ensure_can_remember(
        &self,
        launcher: LauncherId,
        id: AccountId,
    ) -> Result<(), AccountError> {
        self.root.reject_duplicate(launcher, id)
    }

    pub(super) fn credential(
        &self,
        key: AccountKey,
    ) -> Result<Option<CredentialRef>, AccountError> {
        Ok(self.root.find(key)?.credential)
    }

    pub(super) fn remember(
        &mut self,
        launcher: LauncherId,
        account: McAccount,
        old: Option<CredentialRef>,
        fresh: Option<CredentialRef>,
    ) -> Result<(Option<CredentialRef>, bool), AccountError> {
        let changed = self.root.selected_account() != Some(account.id());
        let credential = self.root.remember(launcher, account, old, fresh)?;
        self.save()?;
        Ok((credential, changed))
    }

    pub(super) fn update<T>(
        &mut self,
        change: impl FnOnce(&mut DeviceRootUser) -> Result<T, AccountError>,
    ) -> Result<T, AccountError> {
        let before = self.root.account_ids().collect::<HashSet<_>>();
        let output = change(&mut self.root)?;
        let after = self.root.account_ids().collect::<HashSet<_>>();
        self.removed.extend(before.difference(&after).copied());
        self.save()?;
        Ok(output)
    }

    pub(super) fn cleanup_retired(
        &mut self,
        target: Option<CredentialRef>,
        remove: impl FnMut(CredentialRef) -> bool,
    ) -> Result<bool, AccountError> {
        if self.root.prune_retired(remove) {
            self.save()?;
        }
        Ok(target.is_none_or(|key| !self.root.is_retired(key)))
    }

    fn save(&mut self) -> Result<(), AccountError> {
        self.root.validate()?;
        let launchers = self.root.launchers_file();
        self.archive.selected_account = self.root.selected_account().map(AccountId::directory_id);
        let removed_directories = self.stage_removals()?;
        write_json(&self.owner.launchers_path(), &launchers)?;
        write_json(
            &Document::Archive.path(self.owner.archive_root()),
            &self.archive,
        )?;
        for launcher in self.root.launchers() {
            self.write_launcher(launcher)?;
        }
        for (_, directory, _) in removed_directories {
            match fs::remove_dir_all(&directory) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(AccountError::Write(error)),
            }
        }
        self.removed.clear();
        Ok(())
    }

    fn stage_removals(&mut self) -> Result<Vec<(AccountId, PathBuf, PathBuf)>, AccountError> {
        let mut staged = Vec::with_capacity(self.removed.len());
        for id in self.removed.iter().copied() {
            let target = self.stage_removal(id, &staged)?;
            staged.extend(target);
        }
        for (id, _, _) in &staged {
            self.identity_extra.remove(id);
        }
        Ok(staged)
    }

    fn stage_removal(
        &self,
        id: AccountId,
        staged: &[(AccountId, PathBuf, PathBuf)],
    ) -> Result<Option<(AccountId, PathBuf, PathBuf)>, AccountError> {
        let original = self.owner.account_root(id);
        if !original.exists() {
            return Ok(None);
        }
        let target = ManagedFile::AccountRemoval {
            account: &id.directory_id(),
            nonce: &Uuid::new_v4().to_string(),
        }
        .path(self.owner.archive_root());
        fs::rename(&original, &target).map_err(|error| {
            rollback_removals(staged);
            AccountError::Write(error)
        })?;
        Ok(Some((id, target, original)))
    }

    fn write_launcher(&self, launcher: &LauncherAccount) -> Result<(), AccountError> {
        for account in launcher.accounts() {
            self.write_identity(launcher.id(), account)?;
        }
        Ok(())
    }

    fn write_identity(
        &self,
        launcher: LauncherId,
        account: &McAccount,
    ) -> Result<(), AccountError> {
        let root = self.owner.account_root(account.id);
        let identity = IdentityFile {
            schema_version: IDENTITY_SCHEMA_VERSION,
            launcher,
            account: account.clone(),
            extra: self
                .identity_extra
                .get(&account.id())
                .cloned()
                .unwrap_or_default(),
        };
        write_json(&Document::Identity.path(&root), &identity)?;
        fs::create_dir_all(ManagedFile::AccountCosmetics.path(&root))
            .map_err(AccountError::Write)?;
        let preferences = Document::Preferences.path(&root);
        if !preferences.exists() {
            write_json(
                &preferences,
                &AccountPreferences {
                    schema_version: PREFERENCES_SCHEMA_VERSION,
                    game: Map::new(),
                    playtime: Playtime::default(),
                    extra: Map::new(),
                },
            )?;
        }
        Ok(())
    }
}

fn rollback_removals(removals: &[(AccountId, PathBuf, PathBuf)]) {
    for (_, staged, original) in removals {
        let _ = fs::rename(staged, original);
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), AccountError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| AccountError::Write(io::Error::other(error)))?;
    write_atomic(path, &bytes).map_err(AccountError::Write)
}

#[derive(Deserialize, Serialize)]
struct AccountPreferences {
    schema_version: u32,
    #[serde(default)]
    game: Map<String, Value>,
    #[serde(default)]
    playtime: Playtime,
    #[serde(flatten, default)]
    extra: Map<String, Value>,
}

#[derive(Default, Deserialize, Serialize)]
struct Playtime {
    #[serde(default)]
    total_seconds: u64,
    #[serde(default)]
    session_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_played_at: Option<String>,
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/accounts/src/accounts/document.rs"]
mod tests;
