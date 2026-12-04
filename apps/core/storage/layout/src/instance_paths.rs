use std::path::{Path, PathBuf};
use std::{fs, io};

pub const PROFILE_LOCK_PREFIX: &str = ".profile-lock-";
pub const STAGING_PREFIX: &str = ".staging-";
pub(super) const STAGED_INSTANCE: &str = "instance";

/// A private staging directory and its instance tree, beside the final instance.
pub fn stage_instance(instances: &Path) -> io::Result<(tempfile::TempDir, PathBuf)> {
    fs::create_dir_all(instances)?;
    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(instances)?;
    let directory = staging.path().join(STAGED_INSTANCE);
    fs::create_dir(&directory)?;
    Ok((staging, directory))
}
