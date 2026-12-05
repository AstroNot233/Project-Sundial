use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::{GameDir, GameLayout, VersionPath};

/// Prevents local launch from accepting the outputs of an interrupted processor pass.
pub struct ProcessorMarker {
    path: PathBuf,
    minecraft: bool,
}

impl ProcessorMarker {
    /// The named version must already have passed the caller's version-ID validation.
    pub fn for_version(game: &GameDir, id: &str) -> Self {
        Self {
            path: game.version_path(id, VersionPath::ProcessorIncomplete),
            minecraft: matches!(game.layout(), GameLayout::Minecraft { .. }),
        }
    }

    pub fn is_incomplete(&self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The install lock must cover both this write and the processor pass it announces.
    pub fn begin(&self) -> io::Result<()> {
        let directory = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if self.minecraft {
            ensure_marker_directory(directory)?;
        }
        match File::create_new(&self.path) {
            Ok(file) => file.sync_all()?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        #[cfg(unix)]
        File::open(directory)?.sync_all()?;
        Ok(())
    }

    pub fn complete(&self) -> io::Result<()> {
        fs::remove_file(&self.path)
    }
}

fn ensure_marker_directory(directory: &Path) -> io::Result<()> {
    match fs::create_dir(directory) {
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && directory.symlink_metadata()?.is_dir() =>
        {
            Ok(())
        }
        result => result,
    }
}
