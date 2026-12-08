// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, VersionRef};

use super::*;

const PACK: &str = "mods/example.jar";
const NEXT: &str = "mods/example-2.jar";
const USER: &str = "mods/user.jar";

#[test]
fn unchanged_file_carries_its_disabled_state() {
    assert_eq!(
        single(Some(pin("a")), Some(pin("a")), Some(disk("a", true))),
        Some(FileAction::Keep {
            carry_disabled: true
        })
    );
}

#[test]
fn changed_download_moves_an_unambiguous_project_and_carries_the_disabled_state() {
    let mut old = pin("a");
    old.origin = Some((project(), VersionRef::new(Platform::CurseForge, 100)));
    let mut new = pin("b");
    new.origin = Some((project(), VersionRef::new(Platform::CurseForge, 101)));
    let plan = plan_upgrade(
        &lock(PACK, Some(old)),
        &lock(NEXT, Some(new)),
        &BTreeMap::from([(path(PACK), disk("a", true))]),
        &BTreeMap::new(),
    );
    assert_eq!(
        plan.rows,
        [row(
            Some(&path(PACK)),
            Some(&path(NEXT)),
            FileAction::Replace {
                carry_disabled: true
            }
        )]
    );
}

#[test]
fn a_renamed_pack_file_backs_up_the_user_file_at_its_target() {
    let mut old = pin("a");
    old.origin = Some((project(), VersionRef::new(Platform::CurseForge, 100)));
    let mut new = pin("b");
    new.origin = Some((project(), VersionRef::new(Platform::CurseForge, 101)));
    let plan = plan_upgrade(
        &lock(PACK, Some(old)),
        &lock(NEXT, Some(new)),
        &BTreeMap::from([
            (path(PACK), disk("a", false)),
            (path(NEXT), disk("c", false)),
        ]),
        &BTreeMap::new(),
    );
    assert_eq!(
        plan.rows,
        [
            row(
                Some(&path(NEXT)),
                Some(&path(NEXT)),
                FileAction::BackupUserThenInstall
            ),
            row(Some(&path(PACK)), None, FileAction::Delete),
        ]
    );
}

#[test]
fn a_local_edit_conflicts_when_the_pack_changes_the_same_file() {
    assert_eq!(
        single(Some(pin("a")), Some(pin("b")), Some(disk("c", false))),
        Some(FileAction::Conflict(Conflict::ModifiedReplaced))
    );
    assert_eq!(Resolution::default(), Resolution::KeepMine);
}

#[test]
fn a_removed_pack_file_is_deleted_only_when_unmodified() {
    assert_eq!(
        single(Some(pin("a")), None, Some(disk("a", false))),
        Some(FileAction::Delete)
    );
    assert_eq!(
        single(Some(pin("a")), None, Some(disk("c", false))),
        Some(FileAction::Conflict(Conflict::ModifiedRemoved))
    );
}

#[test]
fn missing_required_files_are_reinstalled_and_missing_optionals_stay_removed() {
    assert_eq!(
        single(Some(pin("a")), Some(pin("a")), None),
        Some(FileAction::ReinstallMissing)
    );
    let mut optional = pin("b");
    optional.option = Some("optional".into());
    assert_eq!(
        single(Some(optional.clone()), Some(optional), None),
        Some(FileAction::KeepMissing)
    );
}

#[test]
fn new_files_install_without_touching_unrelated_user_files() {
    let plan = plan_upgrade(
        &PackLock::default(),
        &lock(PACK, Some(pin("a"))),
        &BTreeMap::from([(path(USER), disk("b", false))]),
        &BTreeMap::new(),
    );
    assert_eq!(
        plan.rows,
        [row(None, Some(&path(PACK)), FileAction::Install)]
    );
}

#[test]
fn a_user_copy_is_backed_up_when_the_target_pack_claims_its_path_or_project() {
    assert_eq!(
        single(None, Some(pin("a")), Some(disk("c", false))),
        Some(FileAction::BackupUserThenInstall)
    );
    let project = project();
    let mut next = pin("a");
    next.origin = Some((project.clone(), VersionRef::new(Platform::CurseForge, 101)));
    let plan = plan_upgrade(
        &PackLock::default(),
        &lock(PACK, Some(next)),
        &BTreeMap::from([(path(USER), disk("c", false))]),
        &BTreeMap::from([(path(USER), project)]),
    );
    assert_eq!(
        plan.rows,
        [row(
            Some(&path(USER)),
            Some(&path(PACK)),
            FileAction::BackupUserThenInstall
        )]
    );
}

#[test]
fn preserved_files_are_installed_only_when_missing() {
    let mut saved = pin("a");
    saved.preserved = true;
    let mut next = pin("b");
    next.preserved = true;
    assert_eq!(
        single(
            Some(saved.clone()),
            Some(next.clone()),
            Some(disk("c", false))
        ),
        Some(FileAction::Keep {
            carry_disabled: false
        })
    );
    assert_eq!(
        single(Some(saved.clone()), Some(next), None),
        Some(FileAction::ReinstallMissing)
    );
    assert_eq!(single(Some(saved), None, Some(disk("a", false))), None);
}

fn single(
    old: Option<LockedFile>,
    new: Option<LockedFile>,
    current: Option<DiskFile>,
) -> Option<FileAction> {
    let current = current.map(|file| (path(PACK), file)).into_iter().collect();
    let plan = plan_upgrade(
        &lock(PACK, old),
        &lock(PACK, new),
        &current,
        &BTreeMap::new(),
    );
    assert!(plan.rows.len() <= 1);
    plan.rows.into_iter().next().map(|row| row.action)
}

fn lock(name: &str, file: Option<LockedFile>) -> PackLock {
    PackLock {
        files: file.map(|file| (path(name), file)).into_iter().collect(),
    }
}

fn path(name: &str) -> PackPath {
    PackPath::parse(name).unwrap()
}

fn pin(hash: &str) -> LockedFile {
    LockedFile {
        sha1: hash.repeat(40),
        size: 3,
        origin: None,
        option: None,
        preserved: false,
    }
}

fn disk(hash: &str, disabled: bool) -> DiskFile {
    DiskFile {
        sha1: hash.repeat(40),
        disabled,
    }
}

fn project() -> ProjectRef {
    ProjectRef::new(Platform::CurseForge, 42)
}

#[test]
fn only_selected_conflicts_require_downloading_the_packs_copy() {
    let plan = plan_upgrade(
        &lock(PACK, Some(pin("a"))),
        &lock(PACK, Some(pin("b"))),
        &BTreeMap::from([(path(PACK), disk("c", false))]),
        &BTreeMap::new(),
    );
    assert!(plan.required_files(&BTreeMap::new()).is_empty());
    assert_eq!(
        plan.required_files(&BTreeMap::from([(path(PACK), Resolution::UsePack)])),
        BTreeSet::from([&path(PACK)])
    );
}
