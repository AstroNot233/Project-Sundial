// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    io::{self, Read},
    sync::{Arc, Mutex},
};

use axlauncher_domain::content::{ProjectRef, VersionRef};
use axlauncher_download_spi::PackOrigins;

use super::{
    Download, GameRequirements, PackError, PlannedDownloads,
    archive::{Archive, Entry},
};

/// The common input to installation, backed by the inspected archive.
pub struct InstallPlan {
    pub(super) name: String,
    pub(super) game: GameRequirements,
    pub(super) bundled: BundledFiles,
    pub(super) downloads: PlannedDownloads,
}

#[derive(Clone)]
pub(super) struct BundledFiles {
    pub(super) entries: Arc<[(String, Entry)]>,
    pub(super) archive: Arc<Mutex<Archive>>,
}

impl BundledFiles {
    pub(super) fn new(entries: Vec<(String, Entry)>, archive: Archive) -> Self {
        Self {
            entries: entries.into(),
            archive: Arc::new(Mutex::new(archive)),
        }
    }
}

impl InstallPlan {
    /// Records a catalog identity for each verified manifest hash it recognizes.
    pub fn identify_downloads(
        &mut self,
        identify: impl Fn(&str) -> Option<(ProjectRef, VersionRef)>,
    ) {
        for file in self
            .downloads
            .files
            .iter_mut()
            .filter(|file| file.origin.is_none())
        {
            file.origin = file.sha1().and_then(&identify);
        }
    }

    /// Keeps only the files an upgrade needs to acquire or extract.
    pub fn retain(&mut self, mut include: impl FnMut(&str) -> bool) {
        self.downloads.files.retain(|file| include(file.path()));
        self.bundled.entries = self
            .bundled
            .entries
            .iter()
            .filter(|(path, _)| include(path))
            .cloned()
            .collect();
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn game(&self) -> &GameRequirements {
        &self.game
    }

    pub fn downloads(&self) -> &[Download] {
        &self.downloads.files
    }

    pub fn bundled_paths(&self) -> impl Iterator<Item = &str> {
        self.bundled.entries.iter().map(|(path, _)| path.as_str())
    }

    /// Data packs stored at the game root may still need to be enabled in a world.
    pub fn has_root_data_packs(&self) -> bool {
        self.downloads
            .files
            .iter()
            .any(|file| file.path().starts_with("datapacks/"))
            || self
                .bundled
                .entries
                .iter()
                .any(|(path, _)| path.starts_with("datapacks/"))
    }

    /// A transport can apply the reader's redirect policy without inspecting the source.
    pub fn download_origins(&self) -> PackOrigins {
        self.downloads.origins
    }

    /// Bundled payloads stream through a host-supplied writer at their final relative paths.
    pub fn write_bundled_files(
        &self,
        mut write: impl FnMut(&str, &mut dyn Read) -> io::Result<()>,
    ) -> Result<(), PackError> {
        let mut archive = self
            .bundled
            .archive
            .lock()
            .map_err(|_| io::Error::other("archive lock poisoned"))?;
        for (path, entry) in &*self.bundled.entries {
            archive.stream(*entry, |input| write(path, input))?;
        }
        Ok(())
    }
}
