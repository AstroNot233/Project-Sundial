use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::StagedProfile;
use axlauncher_storage::{DataDir, DataPath};

use crate::desktop::installation::StagedMinecraftPack;

pub(super) struct Staging {
    directory: PathBuf,
    stage: Option<Stage>,
}

enum Stage {
    Profile(StagedProfile),
    Minecraft(Arc<StagedMinecraftPack>),
}

impl Staging {
    pub(super) fn new(
        data: &DataDir,
        minecraft: Option<(MinecraftRoot, String)>,
        upgrade: bool,
    ) -> Result<Self, String> {
        let (directory, stage) = match minecraft {
            Some((root, name)) => {
                let (stage, directory) = native_stage(data, &root, &name, upgrade)?;
                (directory, Stage::Minecraft(Arc::new(stage)))
            }
            None => {
                let stage = StagedProfile::new(data.path(DataPath::Profiles))
                    .map_err(|error| error.to_string())?;
                (stage.directory().to_owned(), Stage::Profile(stage))
            }
        };
        Ok(Self {
            directory,
            stage: Some(stage),
        })
    }

    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn profile(&self) -> Result<&StagedProfile, String> {
        match &self.stage {
            Some(Stage::Profile(profile)) => Ok(profile),
            _ => Err("Expected an Axolotl workspace stage.".into()),
        }
    }

    pub(super) fn minecraft(&self) -> Option<Arc<StagedMinecraftPack>> {
        match &self.stage {
            Some(Stage::Minecraft(stage)) => Some(Arc::clone(stage)),
            _ => None,
        }
    }

    pub(super) fn into_minecraft(mut self) -> Result<StagedMinecraftPack, String> {
        let Some(Stage::Minecraft(stage)) = self.stage.take() else {
            return Err("Expected a Minecraft pack stage.".into());
        };
        Arc::into_inner(stage)
            .ok_or_else(|| "Minecraft preparation is still using the pack stage.".to_owned())
    }

    pub(super) fn check_path(&self, relative: &str) -> io::Result<()> {
        match &self.stage {
            Some(Stage::Minecraft(stage)) => stage.check_pack_path(relative),
            _ => Ok(()),
        }
    }
}

fn native_stage(
    data: &DataDir,
    root: &MinecraftRoot,
    name: &str,
    upgrade: bool,
) -> Result<(StagedMinecraftPack, PathBuf), String> {
    if !upgrade {
        let stage = StagedMinecraftPack::new(data, root, name)?;
        let directory = stage.directory().to_owned();
        return Ok((stage, directory));
    }
    let stage = StagedMinecraftPack::for_upgrade(data, root, name)?;
    let directory = stage.upgrade_payload();
    std::fs::create_dir(&directory).map_err(|error| error.to_string())?;
    Ok((stage, directory))
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let stage = self.stage.take();
            drop(runtime.spawn_blocking(move || drop(stage)));
        }
    }
}
