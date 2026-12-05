//! Prevents credential loading in workers and propagation through the UI.

use std::fs;
use std::path::Path;

#[test]
fn workers_and_catalog_do_not_load_curseforge_credentials() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for directory in [
        "backend/workers",
        "backend/owners/content",
        "shared/scheduler/src",
        "shared/scheduler-backend/src",
    ] {
        for_rust_file(&root.join(directory), &|path, source| {
            assert!(
                !source.contains("\".env"),
                "provider reads a runtime manifest: {path:?}"
            );
            assert!(
                !source.contains("CURSEFORGE_API_KEY"),
                "provider accesses the process or build-time key: {path:?}"
            );
        });
    }
}

#[test]
fn frontend_and_plugin_do_not_receive_or_resolve_the_key() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for directory in [
        "frontend/app/src",
        "backend/owners/modpack",
        "host/entry/src",
    ] {
        for_rust_file(&root.join(directory), &assert_credential_free);
    }
    let operations = include_str!("../../backend/contracts/spi/src/desktop/operations/content.rs");
    assert!(!operations.contains("curseforge_set_api_key"));
    assert!(!operations.contains("curseforge_api_key_override"));
}

#[test]
fn modpack_acquisition_does_not_resolve_the_curseforge_key() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let service = root.join("backend/core/src/desktop/modpacks/service.rs");
    assert_credential_free(&service, &fs::read_to_string(&service).unwrap());
    for_rust_file(
        &root.join("backend/core/src/desktop/modpacks"),
        &assert_credential_free,
    );
}

fn assert_credential_free(path: &Path, source: &str) {
    for banned in ["CURSEFORGE_API_KEY", "ApiKey", "cdn_key", "download_key"] {
        assert!(!source.contains(banned), "credential path in {path:?}");
    }
}

fn for_rust_file(root: &Path, verify: &impl Fn(&Path, &str)) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            for_rust_file(&path, verify);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            verify(&path, &fs::read_to_string(&path).unwrap());
        }
    }
}
