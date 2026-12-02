// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, Dependency, Platform, VersionRecord, VersionRef};

use super::*;

fn installed(name: &str, dependencies: Vec<Dependency>) -> InstanceUpgradeMod {
    let project = ProjectRef::new(Platform::Modrinth, name);
    let version = VersionRecord {
        reference: VersionRef::new(Platform::Modrinth, name),
        project: project.clone(),
        label: "1.0".into(),
        channel: Channel::Release,
        published_at: 0,
        primary_sha1: None,
        file_name: None,
        loaders: vec!["fabric".into()],
        game_versions: vec!["1.21.1".into()],
        dependencies,
    };
    InstanceUpgradeMod {
        path: format!("mods/{name}.jar"),
        sha1: None,
        project: Some(project),
        change: Change::Keep(Some(Box::new(version))),
        blocked: false,
        force_keep: false,
    }
}

fn requires(name: &str) -> Vec<Dependency> {
    vec![Dependency {
        project: Some(ProjectRef::new(Platform::Modrinth, name)),
        kind: DependencyKind::Required,
    }]
}

#[test]
fn dependencies_are_evaluated_against_the_final_enabled_set() {
    let mut actions = [
        installed("consumer", requires("dependent")),
        installed("dependent", requires("absent")),
        installed("independent", Vec::new()),
    ];
    check_dependencies(&mut actions);
    assert_eq!(
        actions[0].action(),
        InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::DependencyConflict)
    );
    assert_eq!(
        actions[1].action(),
        InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::DependencyConflict)
    );
    assert_eq!(actions[2].action(), InstanceUpgradeModAction::Keep);
    assert!(override_upgrade_blocker(
        &mut actions,
        "mods/dependent.jar",
        true
    ));
    assert_eq!(actions[0].action(), InstanceUpgradeModAction::Keep);
    assert!(override_upgrade_blocker(
        &mut actions,
        "mods/dependent.jar",
        false
    ));
    assert!(matches!(
        actions[0].action(),
        InstanceUpgradeModAction::Disable(_)
    ));
}

#[test]
fn blocker_changes_recompute_a_large_dependency_chain_from_memory() {
    const COUNT: usize = 5000;
    let mut actions: Vec<_> = (0..COUNT)
        .map(|index| installed(&index.to_string(), requires(&(index + 1).to_string())))
        .collect();
    check_dependencies(&mut actions);
    assert!(matches!(
        actions[0].action(),
        InstanceUpgradeModAction::Disable(_)
    ));

    let final_mod = format!("mods/{}.jar", COUNT - 1);
    let started = std::time::Instant::now();
    assert!(override_upgrade_blocker(&mut actions, &final_mod, true));
    let elapsed = started.elapsed();
    println!("{COUNT} blocker decisions recomputed in {elapsed:?}");
    assert!(elapsed < std::time::Duration::from_secs(1));
    assert_eq!(actions[0].action(), InstanceUpgradeModAction::Keep);
}
