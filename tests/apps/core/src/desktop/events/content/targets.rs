// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn loader_targets_use_the_instances_compatibility_rules() {
    for (kind, minecraft, expected) in [
        ("quilt", "1.21.11", &["quilt", "fabric"][..]),
        ("neoforge", "1.20.1", &["neoforge", "forge"][..]),
        ("neoforge", "1.21.11", &["neoforge"][..]),
        ("legacy-fabric", "1.4.7", &["legacy-fabric"][..]),
    ] {
        let game = Game::new(minecraft).with_loader(kind, None);
        let target = from_game(&game).unwrap();
        assert_eq!(target.loaders(), expected);
        assert_eq!(target.minecraft(), minecraft);
    }
    assert!(from_game(&Game::new("1.21.11")).is_none());
    assert!(from_game(&Game::new("1.21.11").with_loader("vanilla", None)).is_none());
    assert!(from_game(&Game::new("1.21.11").with_loader("OptiFine", None)).is_none());
}

#[test]
fn installed_beta_allows_release_and_beta_candidates() {
    let target = from_game(&Game::new("1.21.11").with_loader("fabric", None)).unwrap();
    let target = target.for_installed(Channel::Beta);
    let filters = modrinth(&target);
    assert!(matches!(
        filters.version_types.unwrap().as_slice(),
        [VersionType::Release, VersionType::Beta]
    ));
}
