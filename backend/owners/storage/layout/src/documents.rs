//! Managed document locations and the writer locks that protect them.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::file_lock::{self, LockError, Mode};
use crate::minecraft;

/// A launcher document with a separately locked read-modify-write operation.
#[derive(Clone, Copy)]
pub enum Document {
    Archives,
    Rollout,
    Launchers,
    Settings,
    JavaCatalog,
    Archive,
    Identity,
    Preferences,
    Profile,
    RuntimeReceipt,
}

impl Document {
    /// The document path under its existing app or instance directory.
    pub fn path(self, directory: &Path) -> PathBuf {
        match self {
            Self::Profile => directory.join(".axlprofile"),
            Self::RuntimeReceipt => directory.join(".axlauncher-complete"),
            Self::Archives => layered(directory, "archives.json"),
            Self::Rollout => layered(directory, "rollout.json"),
            Self::Launchers => layered(directory, "launchers.json"),
            Self::Settings => layered(directory, "settings.json"),
            Self::JavaCatalog => layered(directory, "javas.json"),
            Self::Archive => layered(directory, "archive.json"),
            Self::Identity => layered(directory, "identity.json"),
            Self::Preferences => layered(directory, "preferences.json"),
        }
    }

    /// Serializes writers. Runtime installers use a nonblocking lock.
    pub fn lock(self, directory: &Path) -> Result<File, LockError> {
        let (name, mode) = match self {
            Self::Profile => {
                // Windows cannot move a directory while its lock file is open inside it.
                return file_lock::profile(directory, Mode::WaitExclusive);
            }
            Self::Archives => (".axolotl/archives.lock", Mode::WaitExclusive),
            Self::Rollout => (".axolotl/rollout.lock", Mode::WaitExclusive),
            Self::Launchers => (".axolotl/launchers.lock", Mode::WaitExclusive),
            Self::Settings => (".axolotl/settings.lock", Mode::WaitExclusive),
            Self::JavaCatalog => (".axolotl/javas.lock", Mode::WaitExclusive),
            Self::Archive => (".axolotl/archive.lock", Mode::WaitExclusive),
            Self::Identity => (".axolotl/identity.lock", Mode::WaitExclusive),
            Self::Preferences => (".axolotl/preferences.lock", Mode::WaitExclusive),
            Self::RuntimeReceipt => (".axlauncher-install.lock", Mode::TryExclusive),
        };
        file_lock::with_parents(&directory.join(name), mode)
    }

    /// A profile cache writer can leave a busy instance without waiting for its lock.
    pub fn try_lock_profile(directory: &Path) -> Result<File, LockError> {
        file_lock::profile(directory, Mode::TryExclusive)
    }
}

fn layered(directory: &Path, name: &str) -> PathBuf {
    directory.join(".axolotl").join(name)
}

/// A fixed launcher location relative to the directory owned by a workflow.
#[derive(Clone, Copy)]
pub enum ManagedFile<'name> {
    SettingsQuarantine,
    InstanceContentCache,
    InstanceContentStaging,
    InstanceRuntime,
    MinecraftPrivate,
    MinecraftInstallLock,
    MinecraftLocks,
    MinecraftStaging,
    MinecraftStagedFolder(&'name str),
    MinecraftStagedVersion(&'name str),
    MinecraftStagedClient(&'name str),
    MinecraftStagedInputs,
    MinecraftVanillaInput,
    MinecraftLoaderInput,
    MinecraftInstanceSettings,
    MinecraftProcessorIncomplete,
    MinecraftContentCache,
    MinecraftContentStaging,
    ReplacedContent {
        file_name: &'name str,
    },
    ContentIcon {
        digest: &'name str,
        extension: &'name str,
    },
    InstanceOptions,
    InstanceMods,
    AccountCosmetics,
    DownloadBatchOutput(usize),
    RuntimeStaging,
    RuntimePackedObject(&'name str),
}

impl ManagedFile<'_> {
    pub fn path(self, directory: &Path) -> PathBuf {
        match self {
            Self::SettingsQuarantine => directory.join("settings.json.invalid"),
            Self::InstanceContentCache => directory.join(".axlcache"),
            Self::InstanceContentStaging => directory.join(".axl-staging"),
            Self::InstanceRuntime => directory.join(".axl-runtime"),
            Self::MinecraftPrivate => directory.join(minecraft::AXOLOTL_DIRECTORY),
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
            Self::MinecraftVanillaInput => minecraft::inputs(directory).join("vanilla.json"),
            Self::MinecraftLoaderInput => minecraft::inputs(directory).join("loader.json"),
            Self::MinecraftInstanceSettings => minecraft::private_path(directory, "instance.json"),
            Self::MinecraftProcessorIncomplete => {
                minecraft::private_path(directory, "processors-incomplete")
            }
            Self::MinecraftContentCache => minecraft::private_path(directory, "content-cache"),
            Self::MinecraftContentStaging => minecraft::private_path(directory, "content-staging"),
            Self::ReplacedContent { file_name } => directory.join(format!("{file_name}.axl-old")),
            Self::ContentIcon { digest, extension } => {
                directory.join(format!("{digest}.{extension}"))
            }
            Self::InstanceOptions => directory.join("options.txt"),
            Self::InstanceMods => directory.join("mods"),
            Self::AccountCosmetics => layered(directory, "cosmetics"),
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
