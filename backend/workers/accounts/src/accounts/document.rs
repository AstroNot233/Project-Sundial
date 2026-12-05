//! Account documents spread across the L1 launcher directory, the L2 archive
//! selection and one L3 identity file per Minecraft account.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Document, ManagedFile, directory_id, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::hierarchy::{DeviceRootUser, LauncherAccount};
use super::launcher_file::{LAUNCHERS_SCHEMA_VERSION, LaunchersFile};
use super::{AccountError, AccountId, AccountKey, CredentialRef, LauncherId, McAccount};

const IDENTITY_SCHEMA_VERSION: u32 = 1;
const PREFERENCES_SCHEMA_VERSION: u32 = 1;
const ARCHIVE_SCHEMA_VERSION: u32 = 1;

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
        self.archive_root().join(id.directory_id())
    }

    pub(super) fn credential_key(&self, reference: CredentialRef) -> String {
        format!("{}:{}", self.principal, reference.key)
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
        let identities = read_identities(self.archive_root())?;
        let selected_account = archive.selected_account.clone();
        let mut root = DeviceRootUser::from_parts(
            launchers
                .launchers
                .into_iter()
                .map(|launcher| (launcher.id, launcher.name))
                .collect(),
            launchers.selected_launcher,
            identities,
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
}

impl Transaction<'_> {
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
        write_json(&self.owner.launchers_path(), &launchers)?;
        write_json(
            &Document::Archive.path(self.owner.archive_root()),
            &self.archive,
        )?;
        for launcher in self.root.launchers() {
            self.write_launcher(launcher)?;
        }
        for id in self.removed.drain(..) {
            let root = self.owner.account_root(id);
            match fs::remove_dir_all(&root) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(AccountError::Write(error)),
            }
        }
        Ok(())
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
            extra: Map::new(),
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

fn read_launchers(path: &Path) -> Result<LaunchersFile, AccountError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LaunchersFile::default());
        }
        Err(error) => return Err(AccountError::Read(error)),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)?;
    if schema.schema_version != LAUNCHERS_SCHEMA_VERSION {
        return Err(AccountError::UnsupportedSchema(schema.schema_version));
    }
    serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)
}

fn read_archive(root: &Path) -> Result<ArchiveSelection, AccountError> {
    let path = Document::Archive.path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ArchiveSelection::default());
        }
        Err(error) => return Err(AccountError::Read(error)),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)?;
    if schema.schema_version != ARCHIVE_SCHEMA_VERSION {
        return Err(AccountError::UnsupportedSchema(schema.schema_version));
    }
    serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)
}

fn read_identities(root: &Path) -> Result<Vec<(LauncherId, McAccount)>, AccountError> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AccountError::Read(error)),
    };
    let mut identities = Vec::new();
    for entry in entries {
        let entry = entry.map_err(AccountError::Read)?;
        let file_type = entry.file_type().map_err(AccountError::Read)?;
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(directory) = directory_id::decode(&name) else {
            continue;
        };
        let path = Document::Identity.path(&entry.path());
        let contents = match fs::read(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(AccountError::Read(error)),
        };
        let schema: Schema = serde_json::from_slice(&contents).map_err(|_| AccountError::Decode)?;
        if schema.schema_version != IDENTITY_SCHEMA_VERSION {
            return Err(AccountError::UnsupportedSchema(schema.schema_version));
        }
        let identity: IdentityFile =
            serde_json::from_slice(&contents).map_err(|_| AccountError::Decode)?;
        if directory_id::decode(&identity.account.id.directory_id()) != Some(directory) {
            return Err(AccountError::InvalidHierarchy);
        }
        identities.push((identity.launcher, identity.account));
    }
    Ok(identities)
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), AccountError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| AccountError::Write(io::Error::other(error)))?;
    write_atomic(path, &bytes).map_err(AccountError::Write)
}

#[derive(Deserialize)]
struct Schema {
    schema_version: u32,
}

#[derive(Deserialize, Serialize)]
struct IdentityFile {
    schema_version: u32,
    launcher: LauncherId,
    account: McAccount,
    #[serde(flatten, default)]
    extra: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
struct ArchiveSelection {
    schema_version: u32,
    archive_id: String,
    name: String,
    #[serde(default)]
    selected_account: Option<String>,
    #[serde(flatten, default)]
    extra: Map<String, Value>,
}

impl Default for ArchiveSelection {
    fn default() -> Self {
        Self {
            schema_version: ARCHIVE_SCHEMA_VERSION,
            archive_id: directory_id::encode(*uuid::Uuid::nil().as_bytes()),
            name: "Default".to_owned(),
            selected_account: None,
            extra: Map::new(),
        }
    }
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
