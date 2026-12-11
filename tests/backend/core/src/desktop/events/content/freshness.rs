// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use tokio_util::sync::CancellationToken;

use super::super::{listing, round};
use super::*;

#[test]
fn scanning_a_replacement_leaves_the_published_inventory_until_refresh_finishes() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let runtime = runtime().unwrap();
    let stop = CancellationToken::new();
    let first = runtime.block_on(round::run(
        &data,
        &instance,
        &stop,
        RefreshMode::Normal,
        |_, _| {},
    ));
    assert!(matches!(first, RefreshOutcome::Completed(_)));
    let cached = || listing::cached_entries(&instance, &instance.read_cache().unwrap()).unwrap();
    let old = cached();
    let mods = ManagedFile::InstanceMods.path(instance.directory());
    fs::remove_file(mods.join("example.jar")).unwrap();
    fs::write(mods.join("replacement.jar"), b"new content").unwrap();
    let current = round::changed_inventory(&instance, &instance.read_cache().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(current[0].relative_path, "mods/replacement.jar");
    assert_eq!(cached(), old);

    let result = runtime.block_on(round::run(
        &data,
        &instance,
        &stop,
        RefreshMode::Normal,
        |stage, _| {
            if matches!(stage, ContentStage::Hashing | ContentStage::Resolving) {
                assert_eq!(cached(), old);
            }
        },
    ));
    assert!(matches!(result, RefreshOutcome::Completed(_)));
    let current = cached();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].relative_path, "mods/replacement.jar");
    assert_ne!(current[0].sha1, old[0].sha1);
}
