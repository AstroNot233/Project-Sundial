//! Account view data and private account requests, without credential-store references.

use std::{fmt, fmt::Display};

use axlauncher_network_spi::ServiceHost;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use crate::Cancellation as SignInCommit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LauncherId(Uuid);

impl LauncherId {
    pub fn new(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl Display for LauncherId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "uuid", rename_all = "snake_case")]
pub enum AccountId {
    Offline(Uuid),
    Microsoft(Uuid),
    Yggdrasil { profile: Uuid, server: Uuid },
}

impl AccountId {
    pub fn uuid(self) -> Uuid {
        match self {
            Self::Offline(uuid) | Self::Microsoft(uuid) | Self::Yggdrasil { profile: uuid, .. } => {
                uuid
            }
        }
    }

    /// Derives a namespaced L3 directory component from the account kind and identity.
    pub fn directory_id(self) -> String {
        let (namespace, name) = match self {
            Self::Offline(uuid) => (*uuid.as_bytes(), [0u8; 32]),
            Self::Microsoft(uuid) => (*uuid.as_bytes(), [1u8; 32]),
            Self::Yggdrasil { profile, server } => {
                let mut name = [0u8; 32];
                name[..16].copy_from_slice(profile.as_bytes());
                name[16..].copy_from_slice(server.as_bytes());
                (*Uuid::new_v5(&Uuid::NAMESPACE_OID, &name).as_bytes(), name)
            }
        };
        let mut input = [0u8; 48];
        input[..16].copy_from_slice(&namespace);
        input[16..].copy_from_slice(&name);
        axlauncher_storage::directory_id::encode(
            *Uuid::new_v5(&Uuid::NAMESPACE_OID, &input).as_bytes(),
        )
    }

    pub fn is_online(self) -> bool {
        !matches!(self, Self::Offline(_))
    }
}

/// A Minecraft identity within one launcher account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AccountKey {
    launcher: LauncherId,
    id: AccountId,
}

impl AccountKey {
    pub fn new(launcher: LauncherId, id: AccountId) -> Self {
        Self { launcher, id }
    }

    pub fn launcher(self) -> LauncherId {
        self.launcher
    }

    pub fn id(self) -> AccountId {
        self.id
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    url: String,
    name: String,
}

impl Server {
    pub fn new(url: String, name: String) -> Self {
        Self { url, name }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    id: AccountId,
    name: String,
    server: Option<Server>,
    persistence: Option<Persistence>,
}

impl Account {
    pub fn new(
        id: AccountId,
        name: String,
        server: Option<Server>,
        persistence: Option<Persistence>,
    ) -> Self {
        Self {
            id,
            name,
            server,
            persistence,
        }
    }

    pub fn id(&self) -> AccountId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn server(&self) -> Option<&Server> {
        self.server.as_ref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Persistence {
    Saved,
    SessionOnly,
    SignInRequired,
    StoreUnavailable,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSnapshot {
    launchers: Vec<LauncherAccount>,
    launcher: LauncherId,
    accounts: Vec<Account>,
    selected: Option<AccountId>,
}

impl AccountSnapshot {
    pub fn new(
        launchers: Vec<LauncherAccount>,
        launcher: LauncherId,
        accounts: Vec<Account>,
        selected: Option<AccountId>,
    ) -> Self {
        Self {
            launchers,
            launcher,
            accounts,
            selected,
        }
    }

    pub fn launchers(&self) -> impl ExactSizeIterator<Item = &LauncherAccount> {
        self.launchers.iter()
    }

    pub fn launcher(&self) -> LauncherId {
        self.launcher
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Account> {
        self.accounts.iter()
    }

    pub fn selected(&self) -> Option<&Account> {
        let selected = self.selected?;
        self.accounts
            .iter()
            .find(|account| account.id() == selected)
    }

    pub fn selected_key(&self) -> Option<AccountKey> {
        Some(AccountKey::new(self.launcher, self.selected()?.id()))
    }

    pub fn persistence(&self, id: AccountId) -> Option<Persistence> {
        self.accounts
            .iter()
            .find(|account| account.id() == id)?
            .persistence
    }
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherAccount {
    id: LauncherId,
    name: Option<String>,
}

impl LauncherAccount {
    pub fn new(id: LauncherId, name: Option<String>) -> Self {
        Self { id, name }
    }

    pub fn id(&self) -> LauncherId {
        self.id
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    id: Uuid,
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChoiceId(Uuid);

impl ChoiceId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }
}

impl Profile {
    pub fn new(id: Uuid, name: String) -> Self {
        Self { id, name }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Method {
    Browser,
    Device,
}

#[derive(Serialize, Deserialize)]
pub struct Command {
    roots: crate::path::DataRoots,
    dns: axlauncher_network::DnsResolution,
    action: Action,
}

impl Command {
    pub fn new(data: &axlauncher_storage::DataDir, action: Action) -> Self {
        Self {
            roots: crate::path::DataRoots::capture(data),
            dns: crate::dns_resolution(),
            action,
        }
    }

    pub fn into_parts(
        self,
    ) -> std::io::Result<(
        axlauncher_storage::DataDir,
        axlauncher_network::DnsResolution,
        Action,
    )> {
        Ok((self.roots.rebuild()?, self.dns, self.action))
    }
}

#[derive(Serialize, Deserialize)]
pub enum Change {
    Read,
    CreateLauncher {
        name: String,
    },
    SelectLauncher(LauncherId),
    AddOffline {
        launcher: LauncherId,
        name: String,
        uuid: String,
    },
    Select {
        launcher: LauncherId,
        id: Option<AccountId>,
    },
    Remove(AccountKey),
}

/// A credential-free mutation that the account worker committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommittedChange {
    LauncherCreated(LauncherId),
    LauncherSelected(LauncherId),
    OfflineAdded(AccountKey),
    MinecraftSelected {
        launcher: LauncherId,
        selected: Option<AccountId>,
    },
    SignedIn(AccountKey),
    Removed(AccountKey),
}

/// The selection changed by an account commit, without names or credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectionChange {
    Launcher {
        launcher: LauncherId,
        minecraft: Option<AccountId>,
    },
    Minecraft {
        launcher: LauncherId,
        selected: Option<AccountId>,
    },
}

/// A mutation receipt emitted before the worker reads the next snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountCommit {
    change: CommittedChange,
    selection: Option<SelectionChange>,
}

impl AccountCommit {
    pub const fn new(change: CommittedChange, selection: Option<SelectionChange>) -> Self {
        Self { change, selection }
    }

    pub const fn change(self) -> CommittedChange {
        self.change
    }

    pub const fn selection(self) -> Option<SelectionChange> {
        self.selection
    }
}

#[derive(Serialize, Deserialize)]
pub enum Action {
    Change(Change),
    Microsoft {
        launcher: LauncherId,
        method: Method,
        expected: Option<AccountId>,
        proxy: Option<ServiceHost>,
    },
    Yggdrasil {
        launcher: LauncherId,
        url: String,
        username: String,
        password: String,
        expected: Option<AccountId>,
    },
    Choose {
        choice: ChoiceId,
        profile: Profile,
    },
    DiscardChoice(ChoiceId),
    Resolve {
        key: AccountKey,
        proxy: Option<ServiceHost>,
    },
}

#[derive(Serialize, Deserialize)]
pub enum Identity {
    Offline {
        name: String,
    },
    Microsoft {
        name: String,
        access_token: String,
        xuid: Option<String>,
    },
    Yggdrasil {
        name: String,
        access_token: String,
        url: String,
        metadata: String,
    },
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Snapshot {
        snapshot: AccountSnapshot,
        notice: Option<String>,
    },
    Committed(AccountCommit),
    Browser {
        url: String,
    },
    Device {
        url: String,
        code: String,
    },
    Profiles {
        choice: ChoiceId,
        profiles: Vec<Profile>,
    },
    Identity(Identity),
    Saving,
    WriteUnchanged,
    Cancelled,
}
