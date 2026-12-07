use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::instance_paths::STAGED_INSTANCE;

pub(crate) const WORKSPACE_DIRECTORY: &str = ".axolotl";
pub(crate) const MINECRAFT_PRIVATE_DIRECTORY: &str = "AXLauncher";
pub(crate) const NATIVE_ARCHIVE_CACHE: &str = "minecraft-natives";

pub(super) fn staging(root: &Path) -> PathBuf {
    private_path(root, "staging")
}

pub(super) fn staged_folder(staging: &Path, name: &str) -> PathBuf {
    staging.join(STAGED_INSTANCE).join(name)
}

pub(super) fn inputs(staging: &Path) -> PathBuf {
    staging.join("inputs")
}

pub(super) fn private_path(directory: &Path, name: &str) -> PathBuf {
    directory.join(MINECRAFT_PRIVATE_DIRECTORY).join(name)
}

pub(super) fn locks(directory: &Path) -> PathBuf {
    private_path(directory, "locks")
}

pub(super) fn path_digest(path: &Path) -> String {
    hex::encode(Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

pub(super) fn native_directory(
    folder: &Path,
    directory: PathBuf,
    fallback: &Path,
) -> io::Result<PathBuf> {
    if is_ascii(&directory) {
        return Ok(directory);
    }
    ascii_fallback_native_directory(folder, fallback)
}

fn ascii_fallback_native_directory(folder: &Path, fallback: &Path) -> io::Result<PathBuf> {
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
