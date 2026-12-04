use std::io;
use std::path::{Path, PathBuf};

use axlauncher_state::profile::StagedProfile;

pub(super) struct Staging {
    directory: PathBuf,
    profile: Option<StagedProfile>,
}

impl Staging {
    pub(super) fn new(profiles: &Path) -> io::Result<Self> {
        let profile = StagedProfile::new(profiles)?;
        Ok(Self {
            directory: profile.directory().to_owned(),
            profile: Some(profile),
        })
    }

    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn profile(&self) -> Result<&StagedProfile, String> {
        self.profile
            .as_ref()
            .ok_or_else(|| "Missing modpack staging.".to_owned())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let profile = self.profile.take();
            drop(runtime.spawn_blocking(move || drop(profile)));
        }
    }
}
