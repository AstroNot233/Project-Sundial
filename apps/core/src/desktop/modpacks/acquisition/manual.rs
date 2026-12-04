use std::collections::BTreeMap;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

use axlauncher_modpack::{Download, InstallPlan};
use axlauncher_network::verify_reader;
use axlauncher_storage::{AtomicFile, open_for_read};

use super::ManualFilePrompt;

pub(super) fn supply_manual_files(
    files: Vec<ManualFilePrompt>,
    plan: &InstallPlan,
    directory: &Path,
    local: &BTreeMap<String, PathBuf>,
) -> Vec<ManualFilePrompt> {
    files
        .into_iter()
        .filter_map(|file| supply_file(file, plan, directory, local))
        .collect()
}

fn supply_file(
    file: ManualFilePrompt,
    plan: &InstallPlan,
    directory: &Path,
    local: &BTreeMap<String, PathBuf>,
) -> Option<ManualFilePrompt> {
    let Some(source) = local.get(file.path()) else {
        return Some(file);
    };
    let Some(download) = plan
        .downloads()
        .iter()
        .find(|download| download.path() == file.path())
    else {
        return Some(ManualFilePrompt {
            reason: Some("The selected file is not part of this modpack plan.".to_owned()),
            ..file
        });
    };
    match copy_verified(source, &directory.join(file.path()), download) {
        Ok(()) => None,
        Err(error) => Some(ManualFilePrompt {
            reason: Some(error.to_string()),
            ..file
        }),
    }
}

pub(super) fn offer_manual(
    file: &Download,
    reason: Option<String>,
) -> Result<Option<ManualFilePrompt>, String> {
    let Some(url) = file.manual_url() else {
        return Err(format!(
            "{}: {}",
            file.path(),
            reason.as_deref().unwrap_or("no download source")
        ));
    };
    Ok(Some(ManualFilePrompt {
        path: file.path().into(),
        url: url.into(),
        reason,
    }))
}

fn copy_verified(source: &Path, destination: &Path, download: &Download) -> io::Result<()> {
    let mut source = open_for_read(source)?;
    if !source.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "select a regular file",
        ));
    }
    let mut staged = AtomicFile::new(destination)?;
    io::copy(&mut source, staged.file())?;
    let file = staged.rewind()?;
    if let Some(expected) = download.sha1()
        && !verify_reader(&mut *file, expected)?
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "SHA-1 mismatch"));
    }
    file.rewind()?;
    download.verify(file)?;
    staged.commit(destination)
}
