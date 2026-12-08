// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn an_unchecked_local_archive_does_not_make_projects_addable() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let index = ContentIndex::new(&data);
    let hash: Sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d".parse().unwrap();
    let hashes = std::slice::from_ref(&hash);
    let basis = content_basis(root.path(), &ContentDestination::Mods).unwrap();
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let unknown = installed_snapshot(&data, &index, hashes, true, basis.clone()).unwrap();
    assert!(!unknown.is_addable(&project));

    let miss = axlauncher_content_index::Lookup {
        sha1: hash.clone(),
        platform: Platform::Modrinth,
        version: None,
    };
    index
        .session()
        .unwrap()
        .store(&[], &[], &[miss], &[])
        .unwrap();
    let checked = installed_snapshot(&data, &index, hashes, true, basis.clone()).unwrap();
    assert!(checked.is_addable(&project));
    assert!(!checked.is_addable(&ProjectRef::new(Platform::CurseForge, 18)));
    let no_forge = installed_snapshot(&data, &index, hashes, false, basis).unwrap();
    assert!(!no_forge.has_unchecked_files(Platform::CurseForge));
}
