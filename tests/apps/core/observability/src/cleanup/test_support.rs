// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub(super) fn plant(
    root: &Path,
    module: &str,
    name: &str,
    modified: SystemTime,
    length: usize,
) -> PathBuf {
    let directory = root.join(module);
    fs::create_dir_all(&directory).expect("create module directory");
    let path = directory.join(name);
    fs::write(&path, vec![b'x'; length]).expect("write log fixture");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("open log fixture");
    file.set_modified(modified).expect("set fixture mtime");
    path
}

pub(super) fn planted_file(
    root: &Path,
    relative: &str,
    modified: SystemTime,
    length: usize,
) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
    fs::write(&path, vec![b'x'; length]).expect("write fixture");
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("open fixture");
    file.set_modified(modified).expect("set fixture mtime");
    path
}

pub(super) fn days_ago(now: SystemTime, days: u64) -> SystemTime {
    now - Duration::from_secs(days * 86_400)
}

pub(super) fn minutes_ago(now: SystemTime, minutes: u64) -> SystemTime {
    now - Duration::from_secs(minutes * 60)
}
