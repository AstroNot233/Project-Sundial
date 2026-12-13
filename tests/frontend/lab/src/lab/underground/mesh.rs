// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_core::desktop::seed_map::underground::{STONE, VOLUME_SIDE};

/// Solid stone with one air block at local `(9, 10, 9)`.
pub(crate) fn pocket() -> Volume {
    let height = 32;
    let mut volume = Volume {
        origin: [-1, 0, -1],
        height,
        blocks: vec![STONE; VOLUME_SIDE * VOLUME_SIDE * height],
        surface: vec![None; VOLUME_SIDE * VOLUME_SIDE],
        truncated: false,
    };
    volume.blocks[(9 * VOLUME_SIDE + 9) * height + 10] = AIR;
    volume
}

#[test]
fn an_air_pocket_shows_the_six_rock_faces_around_it() {
    let mesh = build(&pocket(), false, 10);
    assert_eq!(mesh.faces.len(), 6);
    assert!(mesh.faces.iter().all(|face| face.layer == Layer::Terrain));
    let sides = mesh
        .faces
        .iter()
        .map(|face| face.side)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(sides.len(), 6);
    assert!(
        mesh.spawn.is_none(),
        "a one-block pocket has no room to stand"
    );
}
