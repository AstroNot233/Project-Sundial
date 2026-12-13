// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn spawn_identity_uses_effective_world_type_without_the_display_dimension() {
    let standard = World::new("10292992", "1.21.3", Dimension::Overworld, 64).unwrap();
    let nether = World::new("10292992", "1.21.3", Dimension::Nether, 128).unwrap();
    let historical = World::new("10292992", "1.2.5", Dimension::Overworld, 64).unwrap();
    assert!(standard.same_spawn(nether));
    assert!(!standard.same_spawn(standard.with_large_biomes(true)));
    assert!(historical.same_spawn(historical.with_large_biomes(true)));
}

#[test]
fn parses_java_seeds_and_preserves_negative_coordinates() {
    let map = |seed| World::new(seed, "1.21.1", Dimension::Overworld, 64).unwrap();
    assert_eq!(map(" hello ").seed, 99_162_322);
    assert_eq!(map("😀").seed, 1_772_899);
    assert_eq!(map("-42").seed, -42);
    let tile = map("0")
        .request(Region {
            x: -1,
            z: -5,
            scale: 4,
            preview: false,
        })
        .unwrap();
    assert_eq!((tile.x, tile.z), (-1, -2));
}

#[test]
fn rejects_unknown_rules_and_out_of_world_coordinates() {
    let end = |version, x| World::new("1", version, Dimension::End, x).unwrap_err();
    assert_eq!(end("1.8", 0), InvalidSlice::Version);
    assert_eq!(end("invalid", 0), InvalidSlice::Version);
    assert_eq!(end("26.2", i32::MIN), InvalidSlice::Coordinates);
}

#[test]
fn layer_toggle_preserves_other_types_and_ship_variants() {
    let mut layers = Layers::default();
    layers.toggle(Feature::Village);
    layers.toggle(Feature::Spawn);
    assert!(layers.contains(Feature::Village) && layers.contains(Feature::Spawn));
    layers.toggle(Feature::Village);
    assert_eq!(layers.count(), 1);
    assert!(layers.contains(Feature::Spawn));
    let city = Marker::decode([-38, 52, Feature::EndCity as i32, 1]).unwrap();
    assert_eq!(city.ship, Some(true));
    assert_eq!(city.kind, Feature::EndCity);
    assert!(Marker::decode([0, 0, 3, -1]).is_err());
}

#[test]
fn coarse_tiles_request_only_markers_that_stay_readable() {
    let mut world = World::new("1", "1.21.1", Dimension::Overworld, 64).unwrap();
    for feature in [Feature::SlimeChunk, Feature::Village, Feature::Stronghold] {
        world.layers.toggle(feature);
    }
    let mask = |scale| {
        world
            .request(Region {
                x: 0,
                z: 0,
                scale,
                preview: false,
            })
            .unwrap()
            .feature
    };
    let all = Feature::SlimeChunk as u32 | Feature::Village as u32 | Feature::Stronghold as u32;
    assert_eq!(mask(4), all);
    assert_eq!(
        mask(16),
        Feature::Village as u32 | Feature::Stronghold as u32
    );
    assert_eq!(mask(64), Feature::Stronghold as u32);
    assert_eq!(mask(256), 0);
}
