// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::ProjectRef;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use axlauncher_storage::{AtomicFile, ManagedFile};
use md5::{Digest, Md5};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{IndexError, IndexSession};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl IconFormat {
    const ALL: [Self; 4] = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp];

    /// Image formats accepted for project icons, identified by their signatures.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(Self::Png);
        }
        if bytes.starts_with(b"\xff\xd8\xff") {
            return Some(Self::Jpeg);
        }
        if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            return Some(Self::Gif);
        }
        (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")).then_some(Self::Webp)
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    fn stored(extension: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.extension() == extension)
    }
}

pub enum PreparedIcon {
    Image(IconFormat, Vec<u8>),
    Refused,
}

impl PreparedIcon {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        match IconFormat::sniff(&bytes) {
            Some(format) => Self::Image(format, bytes),
            None => Self::Refused,
        }
    }
}

impl IndexSession<'_> {
    pub fn icon_needs(
        &self,
        projects: &[(ProjectRef, String)],
    ) -> Result<BTreeSet<ProjectRef>, IndexError> {
        let mut query = self.connection.prepare_cached(ICON_QUERY)?;
        let mut needed = BTreeSet::new();
        for (project, url) in projects {
            let cached = icon(&mut query, project)?;
            let missing = icon_needs(self.icons(), project, url, cached);
            needed.extend(missing.then(|| project.clone()));
        }
        Ok(needed)
    }

    pub fn project_icons(
        &self,
        projects: &[ProjectRef],
    ) -> Result<BTreeMap<ProjectRef, PathBuf>, IndexError> {
        let mut query = self.connection.prepare_cached(ICON_QUERY)?;
        let mut paths = BTreeMap::new();
        for project in projects {
            let path = icon(&mut query, project)?
                .and_then(|(_, format)| format)
                .map(|format| icon_path(self.icons(), project, format))
                .filter(|path| path.is_file());
            paths.extend(path.map(|path| (project.clone(), path)));
        }
        Ok(paths)
    }

    pub fn store_icon(
        &self,
        project: &ProjectRef,
        url: &str,
        prepared: PreparedIcon,
    ) -> Result<(), IndexError> {
        self.write(|transaction, now| {
            commit(transaction, self.icons(), project, url, prepared, now)
        })?;
        self.prune_project_icons(project);
        Ok(())
    }

    pub(super) fn prune_project_icons(&self, project: &ProjectRef) {
        // Re-read the committed record under the writer lock. Another session may have replaced it.
        // The daily collection retries cleanup if a file is temporarily in use.
        let _ = self.write(|transaction, _| prune_project(transaction, self.icons(), project));
    }
}

pub(crate) fn commit(
    connection: &Connection,
    root: &Path,
    project: &ProjectRef,
    url: &str,
    prepared: PreparedIcon,
    now: i64,
) -> Result<(), IndexError> {
    let extension = match prepared {
        PreparedIcon::Image(format, bytes) => {
            let destination = icon_path(root, project, format);
            let mut stage = AtomicFile::new(&destination)?;
            stage.file().write_all(&bytes)?;
            stage.commit(&destination)?;
            Some(format.extension())
        }
        PreparedIcon::Refused => None,
    };
    connection
        .prepare_cached("INSERT OR REPLACE INTO project_icon VALUES (?1, ?2, ?3, ?4)")?
        .execute(params![project.as_str(), url, extension, now])?;
    Ok(())
}

fn icon_needs(
    root: &Path,
    project: &ProjectRef,
    url: &str,
    cached: Option<(String, Option<IconFormat>)>,
) -> bool {
    cached.is_none_or(|(source, extension)| {
        source != url || extension.is_some_and(|format| !icon_path(root, project, format).is_file())
    })
}

const ICON_QUERY: &str = "SELECT source_url, extension FROM project_icon WHERE project_ref = ?1";

fn icon(
    query: &mut rusqlite::Statement<'_>,
    project: &ProjectRef,
) -> rusqlite::Result<Option<(String, Option<IconFormat>)>> {
    query
        .query_row([project.as_str()], |row| {
            let extension = row.get::<_, Option<String>>(1)?;
            Ok((
                row.get(0)?,
                extension.as_deref().and_then(IconFormat::stored),
            ))
        })
        .optional()
}

fn prune_project(
    connection: &Connection,
    root: &Path,
    project: &ProjectRef,
) -> Result<(), IndexError> {
    let mut query = connection.prepare_cached(ICON_QUERY)?;
    let kept = icon(&mut query, project)?.and_then(|(_, format)| format);
    for format in IconFormat::ALL
        .into_iter()
        .filter(|format| Some(*format) != kept)
    {
        remove_icon(icon_path(root, project, format))?;
    }
    Ok(())
}

pub(super) fn index_root(cache: &Path, index: &Path) -> PathBuf {
    let digest = hex::encode(Md5::digest(index.as_os_str().as_encoded_bytes()));
    ManagedFile::ContentIconIndex { digest: &digest }.path(cache)
}

pub(super) fn collect(connection: &Connection, root: &Path) -> Result<(), IndexError> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut query = connection.prepare_cached(
        "SELECT project_ref, extension FROM project_icon WHERE extension IS NOT NULL",
    )?;
    let paths = query
        .query_map([], |row| {
            let project = super::columns::project_ref(row, 0)?;
            let extension: String = row.get(1)?;
            Ok(IconFormat::stored(&extension).map(|format| icon_path(root, &project, format)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let kept: BTreeSet<_> = paths.into_iter().flatten().collect();
    for entry in entries {
        remove_unreferenced(entry?, &kept)?;
    }
    Ok(())
}

fn remove_unreferenced(entry: std::fs::DirEntry, kept: &BTreeSet<PathBuf>) -> io::Result<()> {
    let path = entry.path();
    if !entry.file_type()?.is_file() || !managed_icon(&entry.file_name()) || kept.contains(&path) {
        return Ok(());
    }
    remove_icon(path)
}

fn remove_icon(path: PathBuf) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn managed_icon(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.split_once('.'))
        .is_some_and(|(digest, extension)| {
            digest.len() == 32
                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                && IconFormat::stored(extension).is_some()
        })
}

fn icon_path(root: &Path, project: &ProjectRef, format: IconFormat) -> PathBuf {
    let digest = hex::encode(Md5::digest(project.as_str()));
    ManagedFile::ContentIcon {
        digest: &digest,
        extension: format.extension(),
    }
    .path(root)
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/content/content_index/src/index/icons.rs"]
mod tests;
