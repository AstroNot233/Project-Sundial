// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The instance files one pack may carry.

use std::collections::BTreeSet;

use axlauncher_domain::pack::PackPath;
use axlauncher_storage::InstanceTree;

/// One file a pack may carry, named by its enabled path.
pub(super) struct Candidate {
    pub(super) path: PackPath,
    pub(super) disabled: bool,
}

/// The files a pack carries and the entries a pack cannot express.
pub(super) struct Selection {
    pub(super) files: Vec<Candidate>,
    pub(super) skipped: usize,
    pub(super) duplicates: usize,
}

const LAUNCHER_ROOTS: [&str; 12] = [
    ".axlprofile",
    ".axlpack",
    ".axl-pack-backup",
    ".axl-runtime",
    ".axlcache",
    ".axl-staging",
    ".axlauncher-staging",
    "AXLauncher",
    "logs",
    "crash-reports",
    ".fabric",
    ".mixin.out",
];
const GAME_ROOTS: [&str; 3] = ["versions", "libraries", "assets"];
const PLAYER_ROOTS: [&str; 2] = ["saves", "screenshots"];
const PLAYER_FILES: [&str; 2] = ["options.txt", "servers.dat"];
const LAUNCHER_FILES: [&str; 4] = [
    "changes.json",
    "data/names.sqlite3",
    "content-names.sqlite3",
    "content-names.sqlite3.xz",
];

/// Splits one walked tree into the files a pack carries.
pub(super) fn candidates(tree: InstanceTree, include_player_data: bool) -> Selection {
    let mut selection = Selection {
        files: Vec::with_capacity(tree.files.len()),
        skipped: tree.skipped,
        duplicates: 0,
    };
    let mut parsed = Vec::with_capacity(tree.files.len());
    for path in tree.files.into_iter().map(|file| file.path) {
        if excluded(&path, include_player_data) {
            continue;
        }
        let (enabled, disabled) = split_disabled(&path);
        match PackPath::parse(enabled) {
            Ok(path) => parsed.push(Candidate { path, disabled }),
            Err(_) => selection.skipped += 1,
        }
    }
    let enabled: BTreeSet<String> = parsed
        .iter()
        .filter(|candidate| !candidate.disabled)
        .map(|candidate| candidate.path.as_str().to_owned())
        .collect();
    for candidate in parsed {
        if candidate.disabled && enabled.contains(candidate.path.as_str()) {
            selection.duplicates += 1;
            continue;
        }
        selection.files.push(candidate);
    }
    selection
}

fn split_disabled(path: &str) -> (&str, bool) {
    match path.strip_suffix(".disabled") {
        Some(enabled) if !enabled.is_empty() => (enabled, true),
        _ => (path, false),
    }
}

fn excluded(path: &str, include_player_data: bool) -> bool {
    let first = path.split('/').next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or(path);
    if LAUNCHER_ROOTS
        .iter()
        .chain(GAME_ROOTS.iter())
        .any(|root| root.eq_ignore_ascii_case(first))
    {
        return true;
    }
    if LAUNCHER_FILES
        .iter()
        .any(|file| file.eq_ignore_ascii_case(path))
        || name == ".DS_Store"
        || name.ends_with(".axl-old")
        || (name.starts_with("hs_err_pid") && name.ends_with(".log"))
    {
        return true;
    }
    if include_player_data {
        return false;
    }
    PLAYER_ROOTS
        .iter()
        .any(|root| root.eq_ignore_ascii_case(first))
        || PLAYER_FILES
            .iter()
            .any(|file| file.eq_ignore_ascii_case(path))
}
