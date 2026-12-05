// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn game(minecraft: &str, loader: Option<&str>) -> GameTarget {
    GameTarget {
        minecraft: minecraft.into(),
        loader: loader.map(str::to_owned),
    }
}

#[test]
fn loader_targets_use_the_instances_compatibility_rules() {
    for (kind, minecraft, expected) in [
        ("quilt", "1.21.11", &["quilt", "fabric"][..]),
        ("neoforge", "1.20.1", &["neoforge", "forge"][..]),
        ("neoforge", "1.21.11", &["neoforge"][..]),
        ("legacy-fabric", "1.4.7", &["legacy-fabric"][..]),
    ] {
        let target = target(&game(minecraft, Some(kind))).unwrap();
        assert_eq!(target.loaders(), expected);
        assert_eq!(target.minecraft(), minecraft);
    }
    assert!(target(&game("1.21.11", None)).is_none());
    assert!(target(&game("1.21.11", Some("vanilla"))).is_none());
    assert!(target(&game("1.21.11", Some("OptiFine"))).is_none());
}

#[test]
fn installed_beta_allows_release_and_beta_candidates() {
    let target = target(&game("1.21.11", Some("fabric"))).unwrap();
    let target = target.for_installed(Channel::Beta);
    let filters = modrinth(&target);
    assert!(matches!(
        filters.version_types.unwrap().as_slice(),
        [VersionType::Release, VersionType::Beta]
    ));
}
