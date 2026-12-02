// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::OsStr;
use std::path::Path;

use axlauncher_storage::{CURSEFORGE_API_KEY, WorkerLibrary};

use super::*;
#[test]
fn worker_command_carries_the_log_root_and_sanitizes_credentials() {
    let image = Image::new(WorkerLibrary::Accounts, b"");
    let command = image.command(
        Path::new("/launcher"),
        Path::new("/worker/library.so"),
        Path::new("/data/logs"),
    );
    let arguments: Vec<_> = command.get_args().collect();
    assert_eq!(
        arguments,
        [
            OsStr::new(WORKER_ARGUMENT),
            OsStr::new("accounts"),
            OsStr::new("/worker/library.so"),
        ]
    );
    let environment: Vec<_> = command.get_envs().collect();
    assert!(environment.iter().any(|(key, value)| {
        *key == OsStr::new(LOG_ROOT_VARIABLE) && *value == Some(OsStr::new("/data/logs"))
    }));
    assert!(environment.iter().any(|(key, value)| {
        *key == OsStr::new(LOG_KIND_VARIABLE) && *value == Some(OsStr::new("accounts"))
    }));
    assert!(
        environment
            .iter()
            .any(|(key, value)| { *key == OsStr::new(CURSEFORGE_API_KEY) && value.is_none() })
    );
}
