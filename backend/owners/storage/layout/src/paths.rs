use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::documents::{Document, ManagedFile, Scope};
use crate::file_lock::LockError;
use crate::game_dir::GameDir;
use crate::minecraft::{NATIVE_ARCHIVE_CACHE, WORKSPACE_DIRECTORY};

const DATA_DIR_ENV: &str = "AXLAUNCHER_DATA_DIR";
const APP_DIRECTORY: &str = "AXLauncher";

#[derive(Clone, Copy)]
pub enum WorkerLibrary {
    Downloads,
    Accounts,
    JavaDiscovery,
    InstanceSettings,
    Install,
    Modrinth,
}

impl WorkerLibrary {
    pub fn name(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Accounts => "accounts",
            Self::JavaDiscovery => "java-discovery",
            Self::InstanceSettings => "instance-settings",
            Self::Install => "install",
            Self::Modrinth => "modrinth",
        }
    }

    pub fn log_module(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Accounts => "accounts",
            Self::JavaDiscovery => "java",
            Self::InstanceSettings => "settings",
            Self::Install => "install",
            Self::Modrinth => "content",
        }
    }

    pub fn path(self, scratch: &Path) -> PathBuf {
        scratch.join(
            std::env::consts::DLL_PREFIX.to_owned() + self.name() + std::env::consts::DLL_SUFFIX,
        )
    }
}

/// Locations that can be overridden for the current launcher session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directory {
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    Installed,
    Portable,
    Isolated,
}

/// A fixed location resolved against the active data-directory snapshot.
#[derive(Clone, Copy)]
pub enum DataPath {
    Config,
    ContentIndex,
    ContentIcons,
    Cache,
    Logs,
    Workspace,
    Profiles,
    Temp,
    JavaVersions,
    DownloadProbe,
    AuthAgent,
}

/// Selects the root for a private, automatically removed directory.
#[derive(Clone, Copy)]
pub enum ScratchSpace {
    Task,
    Worker,
}

/// Resolved launcher directories that a worker can keep for its entire operation.
#[derive(Debug, Clone)]
pub struct DataDir {
    config: Arc<DirectoryConfig>,
    last_portable_root: Option<Arc<Path>>,
}

#[derive(Debug, Clone)]
struct DirectoryConfig {
    mode: RunMode,
    data: PathBuf,
    content_index: PathBuf,
    settings: PathBuf,
    content_icons: PathBuf,
    caches: PathBuf,
    logs: PathBuf,
    workspace: PathBuf,
    instances: PathBuf,
    temp: PathBuf,
    game: GameDir,
    java_versions: PathBuf,
    download_debug_file: PathBuf,
    auth_agent: PathBuf,
}

impl DirectoryConfig {
    fn new(
        mode: RunMode,
        data: PathBuf,
        workspace: PathBuf,
        caches: PathBuf,
        temp: PathBuf,
    ) -> Self {
        let meta = workspace.join("meta");
        let game = GameDir::shared(meta.clone(), meta.join(NATIVE_ARCHIVE_CACHE));
        Self {
            mode,
            content_index: caches.join("content.db"),
            settings: data.join("settings"),
            content_icons: caches.join("content-icon"),
            java_versions: meta.join("runtimes"),
            logs: data.join("logs"),
            download_debug_file: caches.join("download-debug.bin"),
            auth_agent: caches
                .join("authlib-injector")
                .join("authlib-injector-1.2.8.jar"),
            data,
            caches,
            instances: workspace.join("profiles"),
            workspace,
            temp,
            game,
        }
    }
}

impl DataDir {
    /// Resolves installed or isolated roots from the launch environment.
    pub fn startup() -> io::Result<Self> {
        let data = std::env::var_os(DATA_DIR_ENV).filter(|root| !root.is_empty());
        if let Some(root) = data {
            return Self::isolated(root);
        }
        let local = dirs::data_local_dir().ok_or_else(|| missing_directory("local data"))?;
        let cache = dirs::cache_dir().ok_or_else(|| missing_directory("cache"))?;
        Self::installed(&local, &cache, &std::env::temp_dir())
    }

    fn installed(local: &Path, cache: &Path, temp: &Path) -> io::Result<Self> {
        let config = absolute_directory(&local.join(APP_DIRECTORY))?;
        let cache = if local == cache {
            config.join("cache")
        } else {
            cache.join(APP_DIRECTORY)
        };
        let cache = absolute_directory(&cache)?;
        let temp = absolute_directory(temp)?;
        let workspace = config.join(WORKSPACE_DIRECTORY);
        Self::from_resolved_roots(RunMode::Installed, config, workspace, cache, temp)
    }

    /// Explicit roots keep data, cache, instances, and scratch files together.
    pub fn isolated(root: impl AsRef<Path>) -> io::Result<Self> {
        let data = absolute_directory(root.as_ref())?;
        let workspace = data.join(WORKSPACE_DIRECTORY);
        let cache = data.join("cache");
        let temp = data.join("tmp");
        Self::from_resolved_roots(RunMode::Isolated, data, workspace, cache, temp)
    }

    /// Rebuilds a worker snapshot from roots already resolved by the host.
    pub fn from_resolved_roots(
        mode: RunMode,
        data: PathBuf,
        workspace: PathBuf,
        cache: PathBuf,
        temp: PathBuf,
    ) -> io::Result<Self> {
        if [&data, &cache, &workspace, &temp]
            .iter()
            .any(|path| !path.is_absolute())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "A worker path is not absolute.",
            ));
        }
        Ok(Self {
            config: Arc::new(DirectoryConfig::new(mode, data, workspace, cache, temp)),
            last_portable_root: None,
        })
    }

    pub fn mode(&self) -> RunMode {
        self.config.mode
    }

    /// The executable directory that anchors paths carried with the portable launcher.
    pub fn portable_root(&self) -> Option<&Path> {
        (self.mode() == RunMode::Portable)
            .then(|| self.identity().parent())
            .flatten()
    }

    pub fn set_last_portable_root(&mut self, previous: Option<&Path>) {
        self.last_portable_root = previous.map(Arc::from);
    }

    /// Rewrites a missing path if it can be found relative to the new portable root.
    pub fn relocate_portable(&self, path: &Path) -> Option<PathBuf> {
        let current = self.portable_root()?;
        let previous = self.last_portable_root.as_deref()?;
        if previous == current || path.try_exists().ok()? {
            return None;
        }
        let candidate = crate::portable::relocate(path, previous, current)?;
        candidate.try_exists().ok()?.then_some(candidate)
    }

    /// `None` restores the default. Invalid input leaves the snapshot unchanged.
    pub fn set_directory(&mut self, directory: Directory, path: Option<&Path>) -> io::Result<()> {
        match directory {
            Directory::Workspace => {
                let workspace = path
                    .map(absolute_directory)
                    .transpose()?
                    .unwrap_or_else(|| {
                        if self.mode() == RunMode::Portable {
                            self.identity().to_owned()
                        } else {
                            self.identity().join(WORKSPACE_DIRECTORY)
                        }
                    });
                let paths = &self.config;
                self.config = Arc::new(DirectoryConfig::new(
                    paths.mode,
                    paths.data.clone(),
                    workspace,
                    paths.caches.clone(),
                    paths.temp.clone(),
                ));
            }
        }
        Ok(())
    }

    /// Opens a selected workspace or creates the default workspace when absent.
    pub fn prepare_workspace(&mut self, selected: Option<&Path>) -> io::Result<()> {
        if let Some(path) = selected {
            if !fs::metadata(path)?.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    "Expected a workspace directory",
                ));
            }
        }
        self.set_directory(Directory::Workspace, selected)?;
        if selected.is_none() {
            fs::create_dir_all(self.path(DataPath::Workspace))?;
        }
        Ok(())
    }

    pub fn path(&self, location: DataPath) -> &Path {
        let paths = &self.config;
        match location {
            DataPath::Config => &paths.data,
            DataPath::ContentIndex => &paths.content_index,
            DataPath::ContentIcons => &paths.content_icons,
            DataPath::Cache => &paths.caches,
            DataPath::Logs => &paths.logs,
            DataPath::Workspace => &paths.workspace,
            DataPath::Profiles => &paths.instances,
            DataPath::Temp => &paths.temp,
            DataPath::JavaVersions => &paths.java_versions,
            DataPath::DownloadProbe => &paths.download_debug_file,
            DataPath::AuthAgent => &paths.auth_agent,
        }
    }

    /// Stable configuration root used to identify a launcher session.
    pub fn identity(&self) -> &Path {
        self.path(DataPath::Config)
    }

    /// Resolves a launcher-owned document in its scope.
    pub fn document(&self, document: Document) -> PathBuf {
        document.path(self.document_directory(document.scope()))
    }

    /// Serializes document writers in the same directory as the document.
    pub fn lock_document(&self, document: Document) -> Result<fs::File, LockError> {
        document.lock(self.document_directory(document.scope()))
    }

    pub fn settings_quarantine(&self, index: usize) -> PathBuf {
        ManagedFile::SettingsQuarantine(index).path(self.document_directory(Scope::Config))
    }

    fn document_directory(&self, scope: Scope) -> &Path {
        match scope {
            Scope::Config => &self.config.settings,
            Scope::Machine => self.path(DataPath::Cache),
        }
    }

    /// A private scratch directory removed when the returned handle is dropped.
    pub fn scratch(&self, space: ScratchSpace) -> io::Result<tempfile::TempDir> {
        match space {
            ScratchSpace::Task => private_scratch(self.path(DataPath::Temp)),
            ScratchSpace::Worker => private_scratch(&self.path(DataPath::Cache).join("workers")),
        }
    }

    /// The same game files and native archive cache serve installation and launch.
    pub fn game(&self) -> &GameDir {
        &self.config.game
    }

    /// A unique cache directory that keeps the outputs of one development test.
    pub fn new_download_debug_batch(&self) -> io::Result<PathBuf> {
        let batches = self.path(DataPath::Cache).join("download-debug-batches");
        fs::create_dir_all(&batches)?;
        tempfile::Builder::new()
            .prefix("batch-")
            .tempdir_in(batches)
            .map(tempfile::TempDir::keep)
    }
}

fn private_scratch(root: &Path) -> io::Result<tempfile::TempDir> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(root)?;
    let mut scratch = tempfile::Builder::new();
    scratch.prefix("AXLauncher-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        scratch.permissions(fs::Permissions::from_mode(0o700));
    }
    scratch.tempdir_in(root)
}

fn missing_directory(kind: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "Cannot determine the system {kind} directory. Set {DATA_DIR_ENV} to use an isolated directory."
        ),
    )
}

fn absolute_directory(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a directory.",
        ));
    }
    let path = std::path::absolute(path)?;
    match fs::metadata(&path) {
        Ok(metadata) if !metadata.is_dir() => Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("{} is not a directory.", path.display()),
        )),
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/storage/layout/src/paths.rs"]
mod tests;
