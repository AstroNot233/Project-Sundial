// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use axlauncher_storage::{AtomicFile, ManagedFile};
use md5::{Digest, Md5};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{ContentIndex, IndexError, ProjectRef};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl IconFormat {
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
        [Self::Png, Self::Jpeg, Self::Gif, Self::Webp]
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

impl ContentIndex {
    pub fn icon_needs(&self, project: &ProjectRef, url: &str) -> Result<bool, IndexError> {
        let connection = self.connection()?;
        Ok(
            icon(&connection, project)?.is_none_or(|(source, extension)| {
                source != url
                    || extension
                        .is_some_and(|format| !icon_path(self.icons(), project, format).is_file())
            }),
        )
    }

    pub fn project_icon(&self, project: &ProjectRef) -> Result<Option<PathBuf>, IndexError> {
        let connection = self.connection()?;
        Ok(icon(&connection, project)?
            .and_then(|(_, format)| format)
            .map(|format| icon_path(self.icons(), project, format))
            .filter(|path| path.is_file()))
    }

    pub fn store_icon(
        &self,
        project: &ProjectRef,
        url: &str,
        prepared: PreparedIcon,
    ) -> Result<(), IndexError> {
        self.write(|transaction, now| {
            commit(transaction, self.icons(), project, url, prepared, now)
        })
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

fn icon(
    connection: &Connection,
    project: &ProjectRef,
) -> rusqlite::Result<Option<(String, Option<IconFormat>)>> {
    connection
        .prepare_cached("SELECT source_url, extension FROM project_icon WHERE project_ref = ?1")?
        .query_row([project.as_str()], |row| {
            let extension = row.get::<_, Option<String>>(1)?;
            Ok((
                row.get(0)?,
                extension.as_deref().and_then(IconFormat::stored),
            ))
        })
        .optional()
}

pub(crate) fn remove(root: &Path, project: &ProjectRef) -> io::Result<()> {
    for format in [
        IconFormat::Png,
        IconFormat::Jpeg,
        IconFormat::Gif,
        IconFormat::Webp,
    ] {
        match std::fs::remove_file(icon_path(root, project, format)) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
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
#[path = "../../../../../../tests/apps/core/content/content_index/src/index/icons.rs"]
mod tests;
