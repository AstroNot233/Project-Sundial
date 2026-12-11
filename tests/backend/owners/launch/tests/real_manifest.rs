// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Checks the launch path against a real launcher installation when one exists.
//!
//! The fixtures in the unit tests are small and hand-written; they cannot catch
//! a mistake that only a real manifest exposes — an optional argument pair, a
//! library declared as a four-part coordinate, a natives entry that is a
//! classifier rather than a map. This test discovers a real installation and
//! asserts against it, and skips (without failing) when there is none, so the
//! suite still runs on a machine that never installed the game.

use axlauncher_storage::GameLayout;
use std::path::{Path, PathBuf};

use axlauncher_launch::{Layout, Session, Target, natives, plan, rules, version};
use axlauncher_storage::{GameDir, VersionPath};

#[path = "installed_minecraft.rs"]
mod installed_minecraft;

/// Directories a launcher's game root may live in, most specific first.
fn candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in ["APPDATA", "LOCALAPPDATA"] {
        let Ok(base) = std::env::var(key) else {
            continue;
        };
        let base = PathBuf::from(base);
        roots.push(base.join(".minecraft"));
        roots.push(base.join("red.ghs.axolotl").join("meta"));
    }
    roots
}

/// The first root that holds at least one version document.
fn installed_root() -> Option<PathBuf> {
    candidate_roots().into_iter().find(|root| {
        std::fs::read_dir(root.join("versions"))
            .map(|entries| entries.flatten().any(|entry| entry.path().is_dir()))
            .unwrap_or(false)
    })
}

fn version_ids(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join("versions")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .collect()
}

#[test]
fn a_real_manifest_yields_a_complete_command() {
    let Some(root) = installed_root() else {
        eprintln!("no installed Minecraft found; skipping");
        return;
    };
    let target = Target::host();
    let game = GameDir::new(&root, GameLayout::Axolotl);
    let mut checked = 0;

    for id in version_ids(&root) {
        let Ok(document) = version::load(&game, &id) else {
            continue;
        };
        if !is_complete(&root, &document, &target) {
            eprintln!("{id}: incomplete install, skipping");
            continue;
        }

        let command = build_command(&root, &id, &document, &target);
        assert_no_placeholders(&id, &command);
        assert_main_class(&id, &document, &command);
        assert_natives(&id, &document, &target);

        eprintln!(
            "{id}: command with {} arguments, all resolved",
            command.args.len()
        );
        checked += 1;
    }

    eprintln!(
        "checked {checked} complete version(s) under {}",
        root.display()
    );
    assert!(
        checked > 0,
        "found an install but no complete version in it"
    );
}

/// Whether every file the version needs for `target` is on disk.
///
/// This asks what the version downloads, not what its classpath holds: a
/// native classifier jar is never a classpath entry, yet its absence still
/// means the install is incomplete.
fn is_complete(root: &Path, document: &version::Version, target: &Target) -> bool {
    if !GameDir::new(root, GameLayout::Axolotl)
        .version_path(document.jar_id(), VersionPath::ClientJar)
        .is_file()
    {
        return false;
    }
    let libraries = root.join("libraries");
    let applicable = document
        .libraries
        .iter()
        .filter(|library| rules::library_applies(library, target));

    let jars = applicable
        .filter_map(|library| library.download())
        .map(|artifact| libraries.join(artifact.path))
        .chain(
            natives::entries(&document.libraries, target)
                .into_iter()
                .map(|entry| libraries.join(entry.path)),
        );

    jars.into_iter().all(|jar| jar.is_file())
}

fn build_command(
    root: &Path,
    id: &str,
    document: &version::Version,
    target: &Target,
) -> axlauncher_spi::game::LaunchCommand {
    let instance = std::env::temp_dir()
        .join("axlauncher-real-manifest")
        .join(id);
    let layout = Layout {
        game_root: GameDir::new(root, GameLayout::Axolotl),
        game_directory: instance.clone(),
        natives_directory: instance.join("natives"),
        launcher_name: "Axolotl Launcher".into(),
        launcher_version: "0.1.0".into(),
        version_name: None,
        game_marker: None,
        java_major: None,
    };

    plan::build(
        Path::new("java"),
        document,
        &layout,
        &Session::offline("Check"),
        target,
        None,
    )
    .unwrap_or_else(|error| panic!("{id}: {error}"))
}

fn assert_no_placeholders(id: &str, command: &axlauncher_spi::game::LaunchCommand) {
    let unresolved: Vec<&String> = command
        .args
        .iter()
        .filter(|argument| argument.contains("${"))
        .collect();
    assert!(
        unresolved.is_empty(),
        "{id}: unresolved placeholders {unresolved:?}"
    );
}

fn assert_main_class(
    id: &str,
    document: &version::Version,
    command: &axlauncher_spi::game::LaunchCommand,
) {
    assert!(
        command
            .args
            .iter()
            .any(|argument| argument == &document.main_class),
        "{id}: main class missing from the command"
    );
}

fn assert_natives(id: &str, document: &version::Version, target: &Target) {
    let jars = natives::entries(&document.libraries, target);
    assert!(
        !jars.is_empty(),
        "{id}: no native jars found for {}",
        target.os
    );
}
