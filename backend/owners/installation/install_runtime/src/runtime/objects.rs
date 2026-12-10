// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Streams verified runtime objects to their final paths.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, FileDownloader};
use axlauncher_install::prepare::Progress;
use axlauncher_storage::{AtomicFile, ManagedFile, open_for_read};
use futures::stream::{self, StreamExt};
use serde::Deserialize;

use super::{RuntimeError, RuntimeFile, safe_join};

const LZMA_MEMORY_LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct Downloads {
    pub(super) raw: Option<Object>,
    lzma: Option<Object>,
}

#[derive(Deserialize)]
pub(super) struct Object {
    url: String,
    pub(super) sha1: String,
    size: Option<u64>,
}

pub(super) async fn place_files(
    downloader: &impl FileDownloader,
    directory: &Path,
    files: BTreeMap<String, RuntimeFile>,
    concurrency: usize,
    report: &mut impl FnMut(Progress),
) -> Result<(), RuntimeError> {
    let files: Vec<_> = files
        .into_iter()
        .filter(|(_, file)| file.kind != "link")
        .collect();
    let total = files
        .iter()
        .filter(|(_, file)| file.downloads.is_some())
        .count();
    let limit = if concurrency == 0 {
        DEFAULT_CONCURRENCY
    } else {
        concurrency
    };
    let mut results = stream::iter(files)
        .map(|(name, file)| async {
            let counted = file.downloads.is_some();
            place(downloader, directory, name, file)
                .await
                .map(|()| counted)
        })
        .buffer_unordered(limit);
    let mut processed = 0;
    report(Progress::Downloading { processed, total });
    while let Some(result) = results.next().await {
        if result? {
            report_file(report, &mut processed, total);
        }
    }
    Ok(())
}

fn report_file(report: &mut impl FnMut(Progress), processed: &mut usize, total: usize) {
    *processed += 1;
    report(Progress::Downloading {
        processed: *processed,
        total,
    });
}

async fn place(
    files: &impl FileDownloader,
    directory: &Path,
    name: String,
    file: RuntimeFile,
) -> Result<(), RuntimeError> {
    let target = safe_join(directory, &name).ok_or_else(|| RuntimeError::Malformed {
        reason: format!("{name:?} is not a path inside the runtime"),
    })?;
    if file.kind == "directory" {
        return fs::create_dir_all(&target).map_err(|source| write_error(target, source));
    }
    let Some(downloads) = file.downloads else {
        return Ok(());
    };
    if let Some(raw) = downloads.raw.as_ref()
        && verified_file(&target, &raw.sha1)?
    {
        return if file.executable {
            make_executable(&target)
        } else {
            Ok(())
        };
    }
    if let Some(lzma) = downloads.lzma {
        let raw = downloads.raw.ok_or_else(|| RuntimeError::Malformed {
            reason: format!("{name:?} has no raw digest"),
        })?;
        let packed = ManagedFile::RuntimePackedObject(&name).path(directory);
        download(files, &packed, &lzma).await?;
        // Finish the decode and publication in the locked worker poll. A detached
        // decoder can outlive cancellation and write into a later installation.
        decode_packed(&packed, &target, &raw)?;
    } else if let Some(raw) = downloads.raw {
        download(files, &target, &raw).await?;
    }
    if file.executable {
        make_executable(&target)?;
    }
    Ok(())
}

async fn download(
    files: &impl FileDownloader,
    path: &Path,
    object: &Object,
) -> Result<(), RuntimeError> {
    files
        .download(
            DownloadJob {
                sources: &[&object.url],
                destination: path,
                sha1: Some(&object.sha1),
                sha1_alternatives: &[],
                size: object.size,
                mode: axlauncher_download_spi::DownloadMode::Batch,
            },
            None,
        )
        .await
        .map_err(|error| RuntimeError::Transfer {
            path: path.to_owned(),
            reason: error.to_string(),
        })
}

fn decode_packed(packed: &Path, target: &Path, raw: &Object) -> Result<(), RuntimeError> {
    let result = decode(packed, target, raw);
    match fs::remove_file(packed) {
        Ok(()) => result,
        Err(error) if error.kind() == io::ErrorKind::NotFound => result,
        Err(error) => {
            if result.is_err() {
                eprintln!(
                    "Could not remove packed runtime object {}: {error}",
                    packed.display()
                );
            }
            result.and(Err(write_error(packed.to_owned(), error)))
        }
    }
}

fn decode(packed: &Path, target: &Path, raw: &Object) -> Result<(), RuntimeError> {
    let source = open_for_read(packed).map_err(|error| write_error(packed.to_owned(), error))?;
    let stream = xz2::stream::Stream::new_lzma_decoder(LZMA_MEMORY_LIMIT).map_err(|error| {
        RuntimeError::Malformed {
            reason: error.to_string(),
        }
    })?;
    let decoder = xz2::read::XzDecoder::new_stream(source, stream);
    let mut file =
        AtomicFile::new(target).map_err(|source| write_error(target.to_owned(), source))?;
    let limit = raw.size.map_or(u64::MAX, |size| size.saturating_add(1));
    let written = io::copy(&mut decoder.take(limit), file.file())
        .map_err(|source| write_error(target.to_owned(), source))?;
    let reader = file
        .rewind()
        .map_err(|source| write_error(target.to_owned(), source))?;
    if raw.size.is_some_and(|size| size != written)
        || !axlauncher_network::verify_reader(reader, &raw.sha1)
            .map_err(|source| write_error(target.to_owned(), source))?
    {
        return Err(RuntimeError::Verify {
            path: target.display().to_string(),
        });
    }
    file.commit(target)
        .map_err(|source| write_error(target.to_owned(), source))
}

fn verified_file(path: &Path, sha1: &str) -> Result<bool, RuntimeError> {
    match open_for_read(path) {
        Ok(mut file) => axlauncher_network::verify_reader(&mut file, sha1)
            .map_err(|source| write_error(path.to_owned(), source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(write_error(path.to_owned(), source)),
    }
}

fn write_error(path: PathBuf, source: io::Error) -> RuntimeError {
    RuntimeError::Write { path, source }
}

fn make_executable(path: &Path) -> Result<(), RuntimeError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|source| RuntimeError::Write {
                path: path.to_path_buf(),
                source,
            })?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(|source| RuntimeError::Write {
            path: path.to_path_buf(),
            source,
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/installation/install_runtime/src/runtime/objects.rs"]
mod tests;
