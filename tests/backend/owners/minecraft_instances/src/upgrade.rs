// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_storage::GameLayout;

use super::*;

const FOLDER: &str = "Linked";

#[test]
fn link_and_original_version_survive_a_failure_at_the_final_move() {
    let fixture = Fixture::new();
    let stage = fixture.stage();
    let expected = fixture.source();
    let upgrade = NativePackUpgrade::prepare(&stage, &expected).unwrap();
    let result = upgrade.publish("1.21.1", &linked("next"), &PackLock::default(), || {
        fs::rename(stage.directory(), stage.staging().join("unpublishable")).unwrap();
        true
    });
    assert!(result.is_err());
    let current = fixture.source();
    assert_eq!(current.link(), expected.link());
    assert_eq!(current.game().minecraft(), Some("1.20.1"));
    assert_eq!(
        fs::read(fixture.source_dir.join("user.txt")).unwrap(),
        b"custom"
    );
    assert_eq!(
        fs::read(fixture.tree.version_path(FOLDER, VersionPath::ClientJar)).unwrap(),
        b"1.20.1"
    );
    assert_eq!(fs::read_dir(fixture.tree.versions()).unwrap().count(), 1);
}

#[test]
fn a_cancelled_native_commit_leaves_the_old_version_in_place() {
    let fixture = Fixture::new();
    let stage = fixture.stage();
    let expected = fixture.source();
    let upgrade = NativePackUpgrade::prepare(&stage, &expected).unwrap();
    assert!(
        upgrade
            .publish("1.21.1", &linked("next"), &PackLock::default(), || false)
            .unwrap()
            .is_none()
    );
    assert_eq!(fixture.source().link(), expected.link());
    assert_eq!(fs::read_dir(fixture.tree.versions()).unwrap().count(), 1);
}

#[test]
fn native_upgrade_refuses_to_change_a_version_that_other_versions_reference() {
    let fixture = Fixture::new();
    let stage = fixture.stage();
    let dependent = fixture.tree.versions().join("Dependent");
    fs::create_dir(&dependent).unwrap();
    fs::write(
        dependent.join("Dependent.json"),
        br#"{"id":"Dependent","inheritsFrom":"Linked"}"#,
    )
    .unwrap();
    assert!(NativePackUpgrade::prepare(&stage, &fixture.source()).is_err());
    assert_eq!(fixture.source().game().minecraft(), Some("1.20.1"));
}

struct Fixture {
    _root: tempfile::TempDir,
    tree: GameDir,
    source_dir: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: root.path().to_owned(),
            },
        );
        let mut staged = StagedInstance::new(tree.clone(), FOLDER).unwrap();
        write_version(&staged, "1.20.1");
        fs::write(staged.directory().join("user.txt"), b"custom").unwrap();
        staged
            .set_pack(&linked("old"), &PackLock::default())
            .unwrap();
        let source_dir = staged.publish("1.20.1").unwrap();
        Self {
            _root: root,
            tree,
            source_dir,
        }
    }

    fn stage(&self) -> StagedInstance {
        let stage = StagedInstance::for_upgrade(self.tree.clone(), FOLDER).unwrap();
        write_version(&stage, "1.21.1");
        stage
    }

    fn source(&self) -> NativePackSource {
        NativePackSource::read(&self.tree, FOLDER, self.source_dir.clone()).unwrap()
    }
}

fn linked(version: &str) -> PackLink {
    PackLink {
        project: ProjectRef::new(Platform::Modrinth, "pack"),
        version: VersionRef::new(Platform::Modrinth, version),
        version_label: version.into(),
        file_name: "pack.mrpack".into(),
        archive_sha1: "a".repeat(40),
        options: std::collections::BTreeSet::new(),
    }
}

fn write_version(stage: &StagedInstance, version: &str) {
    let document = format!(r#"{{"id":"{version}","clientVersion":"{version}"}}"#);
    fs::write(
        ManagedFile::MinecraftVanillaInput.path(stage.staging()),
        document,
    )
    .unwrap();
    fs::write(
        ManagedFile::MinecraftStagedClient(FOLDER).path(stage.staging()),
        version,
    )
    .unwrap();
}
