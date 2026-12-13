// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, Dependency, VersionRecord};
use axlauncher_domain::content::{Platform, VersionRef};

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
        files: Vec::new(),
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
        version: None,
        kind: DependencyKind::Required,
    }]
}

#[test]
fn an_upgrade_uses_the_same_replacement_name_as_a_mod_switch() {
    let mut old = installed("example", Vec::new())
        .planned_version()
        .unwrap()
        .clone();
    old.file_name = Some("example-1.jar".into());
    old.game_versions = vec!["1.20.1".into()];
    let mut latest = installed("example", Vec::new())
        .planned_version()
        .unwrap()
        .clone();
    latest.file_name = Some("example-2.jar".into());
    let entry = ContentEntry::local(
        "mods/custom-example-1-client.jar",
        axlauncher_domain::ResourceKind::Mod,
        0,
        None,
        true,
        crate::UpdateState::Unchecked,
    );
    let target = targets::target(&targets::GameTarget {
        minecraft: "1.21.1".into(),
        loader: Some("fabric".into()),
    })
    .unwrap();
    let action = plan_mod(
        entry,
        UpgradeVersions {
            installed: Some(old),
            candidate: Some(latest),
            checked: true,
        },
        Some(&target),
        false,
        false,
        |_| true,
    );
    assert_eq!(
        action.replacement_file_name("example-2.jar").as_deref(),
        Some("custom-example-2-client.jar")
    );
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
fn mutually_incompatible_mods_leave_one_enabled() {
    let incompatible = |name| {
        vec![Dependency {
            project: Some(ProjectRef::new(Platform::Modrinth, name)),
            version: None,
            kind: DependencyKind::Incompatible,
        }]
    };
    let mut actions = [
        installed("first", incompatible("second")),
        installed("second", incompatible("first")),
    ];
    check_dependencies(&mut actions);
    assert!(matches!(
        actions[0].action(),
        InstanceUpgradeModAction::Disable(_)
    ));
    assert_eq!(actions[1].action(), InstanceUpgradeModAction::Keep);
}

#[test]
fn overriding_a_dependency_blocker_keeps_the_compatible_replacement() {
    let mut actions = [installed("example", requires("absent"))];
    let candidate = actions[0].planned_version().unwrap().clone();
    let reference = candidate.reference.clone();
    actions[0].change = Change::Replace {
        candidate: Box::new(candidate),
        installed_name: None,
    };
    check_dependencies(&mut actions);
    assert!(actions[0].replacement().is_none());
    assert!(override_upgrade_blocker(
        &mut actions,
        "mods/example.jar",
        true
    ));
    assert_eq!(
        actions[0].action(),
        InstanceUpgradeModAction::Replace("1.0")
    );
    assert_eq!(
        actions[0].replacement().map(|version| &version.reference),
        Some(&reference)
    );
    assert!(override_upgrade_blocker(
        &mut actions,
        "mods/example.jar",
        false
    ));
    assert!(actions[0].replacement().is_none());
}

#[test]
fn incomplete_catalog_keeps_unidentified_mods_enabled() {
    let target = Target::new(vec!["fabric".into()], "1.21.1".into(), Channel::Release);
    let entry = ContentEntry::local(
        "mods/example.jar",
        axlauncher_domain::ResourceKind::Mod,
        0,
        None,
        true,
        crate::UpdateState::Unchecked,
    );
    let plan = |incomplete| {
        plan_mod(
            entry.clone(),
            UpgradeVersions::default(),
            Some(&target),
            false,
            incomplete,
            |_| true,
        )
    };
    let partial = plan(true);
    assert_eq!(partial.action(), InstanceUpgradeModAction::Keep);
    assert!(partial.keeps_unverified());
    assert!(!partial.is_overridden());
    assert_eq!(
        plan(false).action(),
        InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::Unidentified)
    );
}

#[test]
fn an_unavailable_mod_cannot_block_an_incompatible_mod() {
    let mut actions = [
        installed(
            "consumer",
            vec![Dependency {
                project: Some(ProjectRef::new(Platform::Modrinth, "incompatible")),
                version: None,
                kind: DependencyKind::Incompatible,
            }],
        ),
        installed("incompatible", requires("dependency")),
        installed("dependency", requires("absent")),
    ];
    check_dependencies(&mut actions);
    assert_eq!(actions[0].action(), InstanceUpgradeModAction::Keep);
    assert_eq!(
        actions[1].action(),
        InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::DependencyConflict),
    );

    assert!(override_upgrade_blocker(
        &mut actions,
        "mods/dependency.jar",
        true,
    ));
    assert_eq!(
        actions[0].action(),
        InstanceUpgradeModAction::Disable(InstanceUpgradeModReason::DependencyConflict),
    );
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
