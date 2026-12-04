// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The host owns process bootstrap and the platform shells only embed images.

use std::fs;
use std::path::Path;

const HOST_ENTRY: &str = include_str!("../../host/entry/src/lib.rs");
const CORE_BOOTSTRAP: &str = include_str!("../../apps/core/src/bootstrap.rs");
const HOST_BOOTSTRAP: &str = include_str!("../../apps/core/src/host_bootstrap.rs");

const WORKER_VARIABLES: [&str; 6] = [
    "AXLAUNCHER_DOWNLOAD_IMAGE",
    "AXLAUNCHER_ACCOUNT_IMAGE",
    "AXLAUNCHER_JAVA_DISCOVERY_IMAGE",
    "AXLAUNCHER_INSTANCE_SETTINGS_IMAGE",
    "AXLAUNCHER_INSTALL_IMAGE",
    "AXLAUNCHER_MODRINTH_IMAGE",
];

const PLATFORM_MAINS: [(&str, &str); 3] = [
    (
        "windows",
        include_str!("../../platforms/windows/src/main.rs"),
    ),
    ("linux", include_str!("../../platforms/linux/src/main.rs")),
    ("macos", include_str!("../../platforms/macos/src/main.rs")),
];

#[test]
fn host_dispatches_workers_before_desktop_logging() {
    let dispatch = HOST_ENTRY
        .find("images.dispatch()")
        .expect("host dispatches worker mode");
    let logging = HOST_ENTRY
        .find("bootstrap::initialize_logging")
        .expect("host initializes desktop logging");
    assert!(
        dispatch < logging,
        "worker dispatch must run before the desktop sink is installed"
    );
}

#[test]
fn host_owns_bootstrap_and_frontend_handoff() {
    assert!(HOST_ENTRY.contains("bootstrap::start(paths)?"));
    assert!(HOST_ENTRY.contains("axlauncher_frontend::run("));
    assert!(HOST_ENTRY.contains("begin_shutdown"));
    assert!(HOST_ENTRY.contains("bootstrap::shutdown_logging"));
    assert!(HOST_BOOTSTRAP.contains("DesktopLifecycle::start()?"));
    assert!(HOST_BOOTSTRAP.contains("bootstrap::initialize(&mut lifecycle, paths)"));
    for stage in [
        "Stage::Config",
        "Stage::Secrets",
        "Stage::Storage",
        "Stage::Identity",
        "Stage::Accounts",
        "Stage::ContentProviders",
    ] {
        assert!(CORE_BOOTSTRAP.contains(stage), "bootstrap observes {stage}");
    }
}

#[test]
fn platform_shells_delegate_to_the_host_with_all_worker_images() {
    assert_eq!(
        HOST_ENTRY.matches("include_bytes!(env!(").count(),
        WORKER_VARIABLES.len(),
        "the host macro embeds exactly six worker images"
    );
    for variable in WORKER_VARIABLES {
        assert!(
            HOST_ENTRY.contains(&format!("\"{variable}\"")),
            "the host macro embeds {variable}"
        );
    }
    for (platform, main) in PLATFORM_MAINS {
        assert!(
            main.contains("axlauncher_host::run(IMAGES)"),
            "{platform} delegates to the host"
        );
        assert!(
            !main.contains("axlauncher_frontend"),
            "{platform} must not name the frontend"
        );
        assert_eq!(
            main.matches("axlauncher_host::worker_images!()").count(),
            1,
            "{platform} uses the shared worker image macro"
        );
        assert!(
            !main.contains("include_bytes!"),
            "{platform} must not duplicate the image block"
        );
    }
}

#[test]
fn platform_manifests_depend_only_on_the_host() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for (platform, _) in PLATFORM_MAINS {
        let manifest =
            fs::read_to_string(root.join("platforms").join(platform).join("Cargo.toml")).unwrap();
        assert!(manifest.contains("axlauncher_host = { workspace = true }"));
        assert!(!manifest.contains("axlauncher_frontend"));
    }
}

#[test]
fn the_shared_platform_entry_fragment_is_gone() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert!(!root.join("platforms/entry.rs").exists());
}
