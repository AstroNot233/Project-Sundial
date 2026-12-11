// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_storage::DataDir;

#[test]
fn discovered_pairs_round_trip_across_sessions() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let index = crate::ContentIndex::new(&data);
    let pairs = [(
        ProjectRef::new(Platform::Modrinth, "sodium"),
        ProjectRef::new(Platform::CurseForge, 42),
    )];
    assert_eq!(
        index
            .session()
            .unwrap()
            .record_equivalences(&pairs)
            .unwrap(),
        1
    );
    assert_eq!(
        index.session().unwrap().learned_equivalences().unwrap(),
        pairs
    );
}

#[test]
fn reversed_pair_rejects_the_whole_batch() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let index = crate::ContentIndex::new(&data);
    let index = index.session().unwrap();
    let modern = ProjectRef::new(Platform::Modrinth, "sodium");
    let forge = ProjectRef::new(Platform::CurseForge, 42);
    assert!(
        index
            .record_equivalences(&[(modern.clone(), forge.clone()), (forge, modern)])
            .is_err()
    );
    assert!(index.learned_equivalences().unwrap().is_empty());
}
