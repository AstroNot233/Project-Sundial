//! Managed document locations and the writer locks that protect them.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::file_lock::{self, LockError, Mode};
use crate::minecraft;

/// A launcher document with a separately locked read-modify-write operation.
#[derive(Clone, Copy)]
pub enum Document {
    Accounts,
    Settings,
    Locations,
    JavaCatalog,
    ContentNamesIndex,
}

pub(crate) enum Scope {
    Config,
    Machine,
}

impl Document {
    pub(crate) fn scope(self) -> Scope {
        match self {
            Self::Accounts | Self::Settings | Self::Locations | Self::JavaCatalog => Scope::Config,
            Self::ContentNamesIndex => Scope::Machine,
        }
    }

    pub(crate) fn path(self, directory: &Path) -> PathBuf {
        directory.join(match self {
            Self::Accounts => "accounts.json",
            Self::Settings => "settings.json",
            Self::Locations => "locations.json",
            Self::JavaCatalog => "javas.json",
            Self::ContentNamesIndex => "content-names.sqlite3",
        })
    }

    pub(crate) fn lock(self, directory: &Path) -> Result<File, LockError> {
        let name = match self {
            Self::Accounts => "accounts.lock",
            Self::Settings => "settings.lock",
            Self::Locations => "locations.lock",
            Self::JavaCatalog => "javas.lock",
            Self::ContentNamesIndex => "content-names.lock",
        };
        file_lock::with_parents(&directory.join(name), Mode::WaitExclusive)
    }
}

/// A document that belongs to a particular instance or runtime directory.
#[derive(Clone, Copy)]
pub enum DirectoryDocument {
    Profile,
    RuntimeReceipt,
}

impl DirectoryDocument {
    /// A profile cache writer can leave a busy instance without waiting for its lock.
    pub fn try_lock_profile(directory: &Path) -> Result<File, LockError> {
        file_lock::profile(directory, Mode::TryExclusive)
    }

    pub fn path(self, directory: &Path) -> PathBuf {
        directory.join(match self {
            Self::Profile => ".axlprofile",
            Self::RuntimeReceipt => ".axlauncher-complete",
        })
    }

    /// Serializes writers. Runtime installers use a nonblocking lock.
    pub fn lock(self, directory: &Path) -> Result<File, LockError> {
        match self {
            // Windows cannot move a directory while its lock file is open inside it.
            Self::Profile => file_lock::profile(directory, Mode::WaitExclusive),
            Self::RuntimeReceipt => file_lock::with_parents(
                &directory.join(".axlauncher-install.lock"),
                Mode::TryExclusive,
            ),
        }
    }
}

/// A fixed launcher location relative to the directory owned by a workflow.
#[derive(Clone, Copy)]
pub enum ManagedFile<'name> {
    SettingsQuarantine(usize),
    InstanceContentCache,
    InstanceContentStaging,
    InstancePackLock,
    InstancePackBackup,
    ContentChangeJournal,
    InstanceRuntime,
    StagedInstance,
    MinecraftPrivate,
    MinecraftInstallLock,
    MinecraftLocks,
    MinecraftStaging,
    MinecraftStagedFolder(&'name str),
    MinecraftStagedVersion(&'name str),
    MinecraftStagedClient(&'name str),
    MinecraftStagedInputs,
    MinecraftUpgradePayload,
    MinecraftVanillaInput,
    MinecraftLoaderInput,
    MinecraftInstanceSettings,
    MinecraftPackLock,
    MinecraftProcessorIncomplete,
    MinecraftContentCache,
    MinecraftContentStaging,
    ReplacedContent {
        file_name: &'name str,
    },
    ContentIconIndex {
        digest: &'name str,
    },
    ContentIcon {
        digest: &'name str,
        extension: &'name str,
    },
    InstanceOptions,
    InstanceCrashReports,
    InstanceLatestLog,
    InstanceDebugLog,
    JvmFatalErrorLog {
        pid: u32,
    },
    InstanceMods,
    InstanceResourcePacks,
    InstanceShaderPacks,
    InstanceSaves,
    WorldDataPacks,
    WorldMarker,
    ContentNamesSource,
    ContentNamesArchive,
    /// The verified names database identity, beside the database itself.
    ContentNamesStamp,
    DownloadBatchOutput(usize),
    RuntimeStaging,
    RuntimePackedObject(&'name str),
}

impl ManagedFile<'_> {
    /// Resolves the managed location relative to its owning directory.
    pub fn relative_path(self) -> PathBuf {
        self.path(Path::new(""))
    }

    pub fn path(self, directory: &Path) -> PathBuf {
        match self {
            Self::SettingsQuarantine(0) => directory.join("settings.json.invalid"),
            Self::SettingsQuarantine(index) => {
                directory.join(format!("settings.json.invalid.{index}"))
            }
            Self::InstanceContentCache => directory.join(".axlcache"),
            Self::InstanceContentStaging => directory.join(".axl-staging"),
            Self::InstancePackLock => directory.join(".axlpack"),
            Self::InstancePackBackup => directory.join(".axl-pack-backup"),
            Self::ContentChangeJournal => directory.join("changes.json"),
            Self::InstanceRuntime => directory.join(".axl-runtime"),
            Self::StagedInstance => directory.join(crate::instance_paths::STAGED_INSTANCE),
            Self::MinecraftPrivate => directory.join(minecraft::MINECRAFT_PRIVATE_DIRECTORY),
            Self::MinecraftInstallLock => minecraft::private_path(directory, "install.lock"),
            Self::MinecraftLocks => minecraft::locks(directory),
            Self::MinecraftStaging => minecraft::staging(directory),
            Self::MinecraftStagedFolder(name) => minecraft::staged_folder(directory, name),
            Self::MinecraftStagedVersion(name) => {
                minecraft::staged_folder(directory, name).join(format!("{name}.json"))
            }
            Self::MinecraftStagedClient(name) => {
                minecraft::staged_folder(directory, name).join(format!("{name}.jar"))
            }
            Self::MinecraftStagedInputs => minecraft::inputs(directory),
            Self::MinecraftUpgradePayload => directory.join("pack-payload"),
            Self::MinecraftVanillaInput => minecraft::inputs(directory).join("vanilla.json"),
            Self::MinecraftLoaderInput => minecraft::inputs(directory).join("loader.json"),
            Self::MinecraftInstanceSettings => minecraft::private_path(directory, "instance.json"),
            Self::MinecraftPackLock => minecraft::private_path(directory, "pack-lock.json"),
            Self::MinecraftProcessorIncomplete => {
                minecraft::private_path(directory, "processors-incomplete")
            }
            Self::MinecraftContentCache => minecraft::private_path(directory, "content-cache"),
            Self::MinecraftContentStaging => minecraft::private_path(directory, "content-staging"),
            Self::ReplacedContent { file_name } => directory.join(format!("{file_name}.axl-old")),
            Self::ContentIconIndex { digest } => directory.join(digest),
            Self::ContentIcon { digest, extension } => {
                directory.join(format!("{digest}.{extension}"))
            }
            Self::InstanceOptions => directory.join("options.txt"),
            Self::InstanceCrashReports => directory.join("crash-reports"),
            Self::InstanceLatestLog => directory.join("logs/latest.log"),
            Self::InstanceDebugLog => directory.join("logs/debug.log"),
            Self::JvmFatalErrorLog { pid } => directory.join(format!("hs_err_pid{pid}.log")),
            Self::InstanceMods => directory.join("mods"),
            Self::InstanceResourcePacks => directory.join("resourcepacks"),
            Self::InstanceShaderPacks => directory.join("shaderpacks"),
            Self::InstanceSaves => directory.join("saves"),
            Self::WorldDataPacks => directory.join("datapacks"),
            Self::WorldMarker => directory.join("level.dat"),
            Self::ContentNamesSource => directory.join("data/names.sqlite3"),
            Self::ContentNamesArchive => directory.join("content-names.sqlite3.xz"),
            Self::ContentNamesStamp => directory.join("content-names.stamp"),
            Self::RuntimeStaging => directory.join(".axlauncher-staging"),
            Self::RuntimePackedObject(name) => Self::RuntimeStaging
                .path(directory)
                .join(format!("{name}.lzma")),
            Self::DownloadBatchOutput(line) => directory.join(format!("{line}.bin")),
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/storage/layout/src/documents.rs"]
mod tests;
