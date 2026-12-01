use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub(crate) const AXOLOTL_DIRECTORY: &str = ".axolotl";
pub(crate) const NATIVE_ARCHIVE_CACHE: &str = "minecraft-natives";

/// Axolotl's private locations relative to a Minecraft root, version folder or game directory.
#[derive(Clone, Copy)]
pub enum MinecraftFile {
    InstallLock,
    Locks,
    Staging,
    InstanceSettings,
    ProcessorIncomplete,
    ContentCache,
    ContentStaging,
}

impl MinecraftFile {
    pub fn path(self, directory: &Path) -> PathBuf {
        directory.join(AXOLOTL_DIRECTORY).join(match self {
            Self::InstallLock => "install.lock",
            Self::Locks => "locks",
            Self::Staging => "staging",
            Self::InstanceSettings => "instance.json",
            Self::ProcessorIncomplete => "processors-incomplete",
            Self::ContentCache => "content-cache",
            Self::ContentStaging => "content-staging",
        })
    }
}

pub(super) fn path_digest(path: &Path) -> String {
    hex::encode(Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

pub(super) fn native_directory(folder: &Path, name: &str, fallback: &Path) -> io::Result<PathBuf> {
    let directory = folder.join(format!("{name}-natives"));
    if is_ascii(&directory) {
        return Ok(directory);
    }
    if is_ascii(fallback) {
        let absolute = std::path::absolute(folder)?;
        return Ok(fallback.join(path_digest(&absolute)));
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "The launcher natives cache {} contains non-ASCII characters.",
            fallback.display()
        ),
    ))
}

fn is_ascii(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().is_ascii()
}
