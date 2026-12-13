// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

pub(super) fn templates(version: i32) -> Option<&'static [u8]> {
    Some(match version {
        260300 => include_bytes!("assets/26.3/structures.gz"),
        260200 => include_bytes!("assets/26.2/structures.gz"),
        260102 => include_bytes!("assets/26.1.2/structures.gz"),
        260100 => include_bytes!("assets/26.1/structures.gz"),
        12111 => include_bytes!("assets/1.21.11/structures.gz"),
        12109 => include_bytes!("assets/1.21.9/structures.gz"),
        12106 => include_bytes!("assets/1.21.6/structures.gz"),
        12105 => include_bytes!("assets/1.21.5/structures.gz"),
        12104 => include_bytes!("assets/1.21.4/structures.gz"),
        12103 => include_bytes!("assets/1.21.3/structures.gz"),
        12101 => include_bytes!("assets/1.21.1/structures.gz"),
        12006 | 12000 => include_bytes!("assets/1.20.6/structures.gz"),
        11904 => include_bytes!("assets/1.19.4/structures.gz"),
        11902 => include_bytes!("assets/1.19.2/structures.gz"),
        11802 | 11800 => include_bytes!("assets/1.18.2/structures.gz"),
        11701 | 11700 => include_bytes!("assets/1.17.1/structures.gz"),
        11605 | 11600 => include_bytes!("assets/1.16.5/structures.gz"),
        11601 => include_bytes!("assets/1.16.1/structures.gz"),
        11502 | 11500 => include_bytes!("assets/1.15.2/structures.gz"),
        11404 | 11400 => include_bytes!("assets/1.14.4/structures.gz"),
        11302 | 11300 => include_bytes!("assets/1.13.2/structures.gz"),
        11202 | 11200 => include_bytes!("assets/1.12.2/structures.gz"),
        11102 | 11100 => include_bytes!("assets/1.11.2/structures.gz"),
        11002 | 11000 => include_bytes!("assets/1.10.2/structures.gz"),
        10904 | 10900 => include_bytes!("assets/1.9.4/structures.gz"),
        _ => return None,
    })
}
pub(super) fn city(version: i32) -> Option<&'static [u8]> {
    Some(match version {
        260300 => include_bytes!("assets/26.3/city.gz"),
        260200 => include_bytes!("assets/26.2/city.gz"),
        260102 => include_bytes!("assets/26.1.2/city.gz"),
        260100 => include_bytes!("assets/26.1/city.gz"),
        12111 => include_bytes!("assets/1.21.11/city.gz"),
        12109 => include_bytes!("assets/1.21.9/city.gz"),
        12106 => include_bytes!("assets/1.21.6/city.gz"),
        12105 => include_bytes!("assets/1.21.5/city.gz"),
        12104 => include_bytes!("assets/1.21.4/city.gz"),
        12103 => include_bytes!("assets/1.21.3/city.gz"),
        12101 => include_bytes!("assets/1.21.1/city.gz"),
        12006 | 12000 => include_bytes!("assets/1.20.6/city.gz"),
        11904 => include_bytes!("assets/1.19.4/city.gz"),
        11902 => include_bytes!("assets/1.19.2/city.gz"),
        _ => return None,
    })
}
/// Ancient city chest loot tables, which the engine's built-in tables do not include.
pub(super) fn city_loot(version: i32) -> Option<&'static [u8]> {
    Some(match version {
        260300 => include_bytes!("assets/26.3/city-loot.gz"),
        260200 => include_bytes!("assets/26.2/city-loot.gz"),
        260102 => include_bytes!("assets/26.1.2/city-loot.gz"),
        260100 => include_bytes!("assets/26.1/city-loot.gz"),
        12111 => include_bytes!("assets/1.21.11/city-loot.gz"),
        12109 => include_bytes!("assets/1.21.9/city-loot.gz"),
        12106 => include_bytes!("assets/1.21.6/city-loot.gz"),
        12105 => include_bytes!("assets/1.21.5/city-loot.gz"),
        12104 => include_bytes!("assets/1.21.4/city-loot.gz"),
        12103 => include_bytes!("assets/1.21.3/city-loot.gz"),
        12101 => include_bytes!("assets/1.21.1/city-loot.gz"),
        12006 | 12000 => include_bytes!("assets/1.20.6/city-loot.gz"),
        11904 => include_bytes!("assets/1.19.4/city-loot.gz"),
        11902 => include_bytes!("assets/1.19.2/city-loot.gz"),
        _ => return None,
    })
}
