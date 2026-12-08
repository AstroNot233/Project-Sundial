use std::{fs::File, path::Path};

use axlauncher_storage::{DataDir, DataPath, RunMode, WorkspaceAccess};

/// Holds shared workspace access while an operation uses the saved location.
pub(super) fn lock_active_workspace(data: &DataDir) -> Result<Option<File>, String> {
    if data.mode() != RunMode::Installed {
        return Ok(None);
    }
    let guard = axlauncher_storage::lock_workspace(data, WorkspaceAccess::Shared)
        .map_err(|error| format!("Workspace is in use: {error}"))?;
    let locations =
        axlauncher_state::locations::load_locations(data).map_err(|error| error.to_string())?;
    let active = locations
        .workspace()
        .unwrap_or(data.path(DataPath::DefaultWorkspace));
    if active != data.path(DataPath::Workspace) {
        return Err(
            "The workspace has changed. Restart the launcher to use the new location.".into(),
        );
    }
    Ok(Some(guard))
}

/// Game and optional loader choice submitted by the desktop creation form.
#[derive(Clone)]
pub struct GameSelection(pub(super) axlauncher_state::profile::Game);

impl GameSelection {
    pub const VANILLA_KIND: &str = axlauncher_state::profile::Game::VANILLA_KIND;

    pub fn new(version: &str) -> Self {
        Self(axlauncher_state::profile::Game::new(version))
    }

    pub fn with_loader(self, kind: &str, version: Option<String>) -> Self {
        Self(self.0.with_loader(kind, version))
    }

    pub fn minecraft(&self) -> &str {
        &self.0.minecraft
    }

    pub fn loader(&self) -> Option<(&str, Option<&str>)> {
        self.0
            .loader
            .as_ref()
            .map(|loader| (loader.kind.as_str(), loader.version.as_deref()))
    }
}

impl From<axlauncher_state::profile::Game> for GameSelection {
    fn from(game: axlauncher_state::profile::Game) -> Self {
        Self(game)
    }
}

/// A desktop session's resolved paths, without storage operations.
#[derive(Clone, Debug)]
pub struct DataRoot(pub(super) DataDir);

impl DataRoot {
    pub fn identity(&self) -> &Path {
        self.0.identity()
    }

    pub fn workspace(&self) -> &Path {
        self.0.path(DataPath::Workspace)
    }

    pub fn profiles(&self) -> &Path {
        self.0.path(DataPath::Profiles)
    }

    pub fn game_root(&self) -> &Path {
        self.0.game().root()
    }

    pub fn same_content_scope(&self, other: &Self) -> bool {
        self.identity() == other.identity()
            && self.profiles() == other.profiles()
            && self.0.path(DataPath::Cache) == other.0.path(DataPath::Cache)
    }
}

impl From<DataDir> for DataRoot {
    fn from(value: DataDir) -> Self {
        Self(value)
    }
}
