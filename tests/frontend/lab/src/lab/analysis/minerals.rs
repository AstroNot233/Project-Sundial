// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::collections::HashSet;

#[test]
fn tiles_partition_the_area_and_scan_one_chunk_around_it() {
    let rect = [[-40, 5], [150, 300]];
    let units = units(rect, &[OreKind::Diamond, OreKind::IronVein]);
    let diamond = units.iter().filter(|unit| unit.ore == OreKind::Diamond);
    let mut covered = HashSet::new();
    let mut scanned = HashSet::new();
    for unit in diamond {
        scanned.extend(unit.chunks.iter().copied());
        let [min, max] = unit.area;
        let blocks = (min[0]..=max[0]).flat_map(|x| (min[1]..=max[1]).map(move |z| [x, z]));
        covered.extend(blocks);
    }
    let width = usize::try_from((150 + 40 + 1) * (300 - 5 + 1)).unwrap();
    assert_eq!(covered.len(), width);
    assert!(scanned.contains(&[-4, -1]) && scanned.contains(&[10, 19]));
    assert!(!scanned.contains(&[-5, 0]));
}

#[test]
fn veins_count_with_their_ore() {
    assert_eq!(group(OreKind::IronVein), OreKind::Iron);
    assert_eq!(group(OreKind::CopperVein), OreKind::Copper);
    assert_eq!(group(OreKind::Diamond), OreKind::Diamond);
}
