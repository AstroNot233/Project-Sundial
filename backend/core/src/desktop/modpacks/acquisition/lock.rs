// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::Path};

use axlauncher_content_index::{hash_file, hash_reader};
use axlauncher_domain::pack::{LockedFile, PackLock, PackPath};
use axlauncher_modpack::{Download, InstallPlan};
use axlauncher_worker::Cancellation;

pub(in crate::desktop::modpacks) fn build_lock(
    plan: &InstallPlan,
    staging: &Path,
    cancel: &Cancellation,
) -> Result<PackLock, String> {
    let inputs = plan
        .downloads()
        .iter()
        .map(|file| (file.path(), Some(file)))
        .chain(plan.bundled_paths().map(|path| (path, None)));
    let mut lock = PackLock::default();
    for (path, download) in inputs {
        if let Some(file) = locked_file(staging, path, download, cancel)? {
            register(&mut lock, path, file)?;
        }
    }
    lock.validate()?;
    Ok(lock)
}

pub(in crate::desktop::modpacks) fn candidate_lock(
    plan: &InstallPlan,
    cancelled: &impl Fn() -> bool,
) -> Result<PackLock, String> {
    let mut lock = PackLock::default();
    for file in plan.downloads() {
        register(
            &mut lock,
            file.path(),
            LockedFile {
                sha1: file.sha1().unwrap_or_default().to_ascii_lowercase(),
                size: file.size_hint().unwrap_or_default(),
                origin: file.origin().cloned(),
                option: file.option().map(str::to_owned),
                preserved: enabled_path(file.path())?.is_preserved(),
            },
        )?;
    }
    plan.write_bundled_files(|path, input| {
        let (sha1, size) = hash_reader(input, cancelled).map_err(io::Error::other)?;
        register(
            &mut lock,
            path,
            LockedFile {
                sha1,
                size,
                origin: None,
                option: None,
                preserved: enabled_path(path).map_err(io::Error::other)?.is_preserved(),
            },
        )
        .map_err(io::Error::other)
    })
    .map_err(|error| error.to_string())?;
    Ok(lock)
}

pub(in crate::desktop::modpacks) fn enabled_path(path: &str) -> Result<PackPath, String> {
    let enabled = path.strip_suffix(".disabled").unwrap_or(path);
    PackPath::parse(enabled).map_err(|error| error.to_string())
}

fn register(lock: &mut PackLock, path: &str, file: LockedFile) -> Result<(), String> {
    let key = enabled_path(path)?;
    if lock.files.insert(key, file).is_some() {
        return Err(format!(
            "The pack contains conflicting enabled and disabled files for {path}."
        ));
    }
    Ok(())
}

fn locked_file(
    staging: &Path,
    path: &str,
    download: Option<&Download>,
    cancel: &Cancellation,
) -> Result<Option<LockedFile>, String> {
    if cancel.is_cancelled() {
        return Err("Modpack installation cancelled.".into());
    }
    let destination = staging.join(path);
    let metadata = match destination.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => metadata,
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && download.is_some_and(|file| file.manual_url().is_some()) =>
        {
            return Ok(None);
        }
        _ => {
            return Err(format!(
                "The staged pack file {path} is missing or invalid."
            ));
        }
    };
    let sha1 = match download.and_then(Download::sha1) {
        Some(sha1) => sha1.to_ascii_lowercase(),
        None => hash_file(&destination, || cancel.is_cancelled())
            .map_err(|error| error.to_string())?
            .sha1
            .to_string(),
    };
    Ok(Some(LockedFile {
        sha1,
        size: metadata.len(),
        origin: download.and_then(Download::origin).cloned(),
        option: download.and_then(Download::option).map(str::to_owned),
        preserved: PackPath::parse(path)
            .map_err(|error| error.to_string())?
            .is_preserved(),
    }))
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/modpacks/acquisition/lock.rs"]
mod tests;
