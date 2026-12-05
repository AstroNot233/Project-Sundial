use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::{GameDir, GameLayout, device_user::DeviceUserId, directory_id};

pub(super) const AXOLOTL_DIRECTORY: &str = ".axolotl";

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

/// The startup decision captured in the path snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    Installed,
    Portable,
}

/// A fixed location resolved against the active data-directory snapshot.
#[derive(Clone, Copy)]
pub enum DataPath {
    Root,
    DeviceRoot,
    ArchiveRoot,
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
    paths: Arc<ResolvedPaths>,
}

/// Physical roots of the four storage layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layers {
    global: PathBuf,
    device_user: PathBuf,
    archive: PathBuf,
    account: Option<PathBuf>,
}

impl Layers {
    pub fn new(
        global: PathBuf,
        device_user: PathBuf,
        archive: PathBuf,
        account: Option<PathBuf>,
    ) -> Self {
        Self {
            global,
            device_user,
            archive,
            account,
        }
    }

    pub fn global(&self) -> &Path {
        &self.global
    }

    pub fn device_user(&self) -> &Path {
        &self.device_user
    }

    pub fn archive(&self) -> &Path {
        &self.archive
    }

    pub fn account(&self) -> Option<&Path> {
        self.account.as_deref()
    }
}

#[derive(Debug, Clone)]
struct ResolvedPaths {
    layers: Layers,
    mode: RunMode,
    content_index: PathBuf,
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

impl DataDir {
    /// Builds a snapshot for an explicitly selected installed data root.
    pub fn isolated(root: impl AsRef<Path>) -> io::Result<Self> {
        Self::resolve_layers(absolute_directory(root.as_ref())?, None)
    }

    pub(super) fn resolve_layers(global: PathBuf, portable: Option<PathBuf>) -> io::Result<Self> {
        let owner = DeviceUserId::current(&global.join(AXOLOTL_DIRECTORY).join("device-users"))?;
        let user = global.join(owner.as_str());
        let (archive, mode) = match portable {
            Some(archive) => (archive, RunMode::Portable),
            None => (
                user.join(directory_id::encode(*Uuid::nil().as_bytes())),
                RunMode::Installed,
            ),
        };
        Self::from_resolved_roots(Layers::new(global, user, archive, None), mode)
    }

    /// Rebuilds a snapshot from absolute roots, without filesystem probes.
    pub fn from_resolved_roots(layers: Layers, mode: RunMode) -> io::Result<Self> {
        if [layers.global(), layers.device_user(), layers.archive()]
            .into_iter()
            .chain(layers.account())
            .any(|path| !path.is_absolute())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "A launcher root is not absolute.",
            ));
        }
        let global = layers.global.join(AXOLOTL_DIRECTORY);
        let caches = global.join("cache");
        let workspace = layers.archive.join(AXOLOTL_DIRECTORY);
        let share = match mode {
            RunMode::Installed => &global,
            RunMode::Portable => &workspace,
        }
        .join("share");
        let game = GameDir::new(share.clone(), GameLayout::AxolotlShared);
        Ok(Self {
            paths: Arc::new(ResolvedPaths {
                mode,
                content_index: global.join("data").join("content.db"),
                content_icons: caches.join("content-icon"),
                java_versions: share.join("java"),
                logs: layers.device_user.join(AXOLOTL_DIRECTORY).join("logs"),
                download_debug_file: caches.join("download-debug.bin"),
                auth_agent: share
                    .join("authlib-injector")
                    .join("authlib-injector-1.2.8.jar"),
                layers,
                caches,
                instances: workspace.join("profiles"),
                workspace,
                temp: global.join("tmp"),
                game,
            }),
        })
    }

    /// Rebuilds the snapshot with an optional selected Minecraft account root.
    pub fn with_account(&self, account: Option<PathBuf>) -> io::Result<Self> {
        if account.as_ref().is_some_and(|path| !path.is_absolute()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The account root is not absolute.",
            ));
        }
        let layers = self.paths.layers.clone();
        let layers = Layers::new(
            layers.global().to_path_buf(),
            layers.device_user().to_path_buf(),
            layers.archive().to_path_buf(),
            account,
        );
        Self::from_resolved_roots(layers, self.paths.mode)
    }

    pub fn layers(&self) -> &Layers {
        &self.paths.layers
    }

    pub fn run_mode(&self) -> RunMode {
        self.paths.mode
    }

    pub fn path(&self, location: DataPath) -> &Path {
        let paths = &self.paths;
        match location {
            DataPath::Root => match paths.mode {
                RunMode::Installed => paths.layers.global(),
                RunMode::Portable => paths.layers.archive(),
            },
            DataPath::DeviceRoot => paths.layers.device_user(),
            DataPath::ArchiveRoot => paths.layers.archive(),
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

    /// A private scratch directory removed when the returned handle is dropped.
    pub fn scratch(&self, space: ScratchSpace) -> io::Result<tempfile::TempDir> {
        match space {
            ScratchSpace::Task => private_scratch(self.path(DataPath::Temp)),
            ScratchSpace::Worker => private_scratch(&self.path(DataPath::Cache).join("workers")),
        }
    }

    /// The same game files and native archive cache serve installation and launch.
    pub fn game(&self) -> &GameDir {
        &self.paths.game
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

pub(super) fn absolute_directory(path: &Path) -> io::Result<PathBuf> {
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
