// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::WorkerLibrary;

use super::*;

#[test]
fn every_embedded_worker_has_a_distinct_log_target() {
    let cases = [
        (WorkerLibrary::Downloads, "downloads", "downloads"),
        (WorkerLibrary::Accounts, "accounts", "accounts"),
        (WorkerLibrary::JavaDiscovery, "java", "java-discovery"),
        (
            WorkerLibrary::InstanceSettings,
            "settings",
            "instance-settings",
        ),
        (WorkerLibrary::Install, "install", "install"),
        (WorkerLibrary::Modrinth, "content", "modrinth"),
    ];

    for (kind, module, file_kind) in cases {
        let image = Image::new(kind, b"");
        assert_eq!(image.log_module(), module);
        assert_eq!(image.log_kind(), file_kind);
        assert!(image.matches(std::ffi::OsStr::new(file_kind)));
    }
}
