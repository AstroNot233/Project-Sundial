// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Translation keys for engine piece codes, End city parts, shipwrecks and loot tables.

pub(super) fn piece_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "TeDP" => "seed-map.names.desert-pyramid",
        "TeJP" => "seed-map.names.jungle-temple",
        "TeSH" => "seed-map.names.swamp-hut",
        "BTP" => "seed-map.names.buried-treasure",
        "RUPO" => "seed-map.names.ruined-portal",
        "SHS" => "seed-map.names.stronghold-straight",
        "SHPH" => "seed-map.names.stronghold-prison",
        "SHLT" => "seed-map.names.stronghold-left",
        "SHRT" => "seed-map.names.stronghold-right",
        "SHRC" => "seed-map.names.stronghold-crossing",
        "SHSSD" => "seed-map.names.stronghold-stairs-straight",
        "SHSD" => "seed-map.names.stronghold-stairs",
        "SH5C" => "seed-map.names.stronghold-five",
        "SHCC" => "seed-map.names.stronghold-chest",
        "SHLi" => "seed-map.names.stronghold-library",
        "SHPR" => "seed-map.names.stronghold-portal",
        "SHFC" => "seed-map.names.stronghold-filler",
        "NeStart" => "seed-map.names.fortress-start",
        "NeBS" => "seed-map.names.fortress-bridge",
        "NeBCr" => "seed-map.names.fortress-crossing",
        "NeRC" => "seed-map.names.fortress-fortified",
        "NeSR" => "seed-map.names.fortress-stairs",
        "NeMT" => "seed-map.names.fortress-spawner",
        "NeCE" => "seed-map.names.fortress-entrance",
        "NeSC" => "seed-map.names.fortress-corridor",
        "NeSCSC" => "seed-map.names.fortress-corridor-crossing",
        "NeSCRT" => "seed-map.names.fortress-right",
        "NeSCLT" => "seed-map.names.fortress-left",
        "NeCCS" => "seed-map.names.fortress-corridor-stairs",
        "NeCTB" => "seed-map.names.fortress-t",
        "NeCSR" => "seed-map.names.fortress-wart",
        "NeBEF" => "seed-map.names.fortress-end",
        "igloo/top" => "seed-map.names.igloo-top",
        "igloo/middle" => "seed-map.names.igloo-middle",
        "igloo/bottom" => "seed-map.names.igloo-bottom",
        "pillager_outpost/watchtower" => "seed-map.names.watchtower",
        "bastion/units/walls/wall_base" => "seed-map.names.bastion-wall",
        "bastion/hoglin_stable/ramparts/ramparts_3" => "seed-map.names.bastion-rampart",
        "bastion/treasure/ramparts/mid_wall_main" => "seed-map.names.bastion-mid-wall",
        "bastion/bridge/starting_pieces/entrance" => "seed-map.names.bastion-entrance",
        _ => return None,
    })
}

pub(super) fn end_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "base_floor" => "seed-map.names.end-base-floor",
        "base_roof" => "seed-map.names.end-base-roof",
        "bridge_end" => "seed-map.names.end-bridge-end",
        "bridge_gentle_stairs" => "seed-map.names.end-gentle",
        "bridge_piece" => "seed-map.names.end-bridge",
        "bridge_steep_stairs" => "seed-map.names.end-steep",
        "fat_tower_base" => "seed-map.names.end-fat-base",
        "fat_tower_middle" => "seed-map.names.end-fat-middle",
        "fat_tower_top" => "seed-map.names.end-fat-top",
        "second_floor_1" => "seed-map.names.end-second-1",
        "second_floor_2" => "seed-map.names.end-second-2",
        "second_roof" => "seed-map.names.end-second-roof",
        "ship" => "seed-map.names.end-ship",
        "third_floor_1" => "seed-map.names.end-third-1",
        "third_floor_2" => "seed-map.names.end-third-2",
        "third_roof" => "seed-map.names.end-third-roof",
        "tower_base" => "seed-map.names.end-tower-base",
        "tower_floor" => "seed-map.names.end-tower-floor",
        "tower_piece" => "seed-map.names.end-tower-piece",
        "tower_top" => "seed-map.names.end-tower-top",
        _ => return None,
    })
}

pub(super) fn ship_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "with_mast" => "seed-map.names.ship-mast",
        "upsidedown_full" => "seed-map.names.ship-up-full",
        "upsidedown_fronthalf" => "seed-map.names.ship-up-front",
        "upsidedown_backhalf" => "seed-map.names.ship-up-back",
        "sideways_full" => "seed-map.names.ship-side-full",
        "sideways_fronthalf" => "seed-map.names.ship-side-front",
        "sideways_backhalf" => "seed-map.names.ship-side-back",
        "rightsideup_full" => "seed-map.names.ship-full",
        "rightsideup_fronthalf" => "seed-map.names.ship-front",
        "rightsideup_backhalf" => "seed-map.names.ship-back",
        _ => return None,
    })
}

pub(super) fn table_key(name: &str) -> Option<&'static str> {
    Some(match name {
        "desert_pyramid" => "seed-map.names.loot-desert",
        "jungle_temple" => "seed-map.names.loot-jungle",
        "jungle_temple_dispenser" => "seed-map.names.loot-dispenser",
        "igloo_chest" => "seed-map.names.loot-igloo",
        "pillager_outpost" => "seed-map.names.loot-outpost",
        "shipwreck_supply" => "seed-map.names.loot-ship-supply",
        "shipwreck_map" => "seed-map.names.loot-ship-map",
        "shipwreck_treasure" => "seed-map.names.loot-ship-treasure",
        "nether_bridge" => "seed-map.names.loot-fortress",
        "bastion_other" => "seed-map.names.loot-bastion",
        "bastion_bridge" => "seed-map.names.loot-bastion-bridge",
        "bastion_treasure" => "seed-map.names.loot-bastion-treasure",
        "bastion_hoglin_stable" => "seed-map.names.loot-bastion-stable",
        "end_city_treasure" => "seed-map.names.loot-end",
        "stronghold_library" => "seed-map.names.loot-library",
        "stronghold_corridor" => "seed-map.names.loot-corridor",
        "stronghold_crossing" => "seed-map.names.loot-crossing",
        "buried_treasure" => "seed-map.names.loot-buried",
        "ruined_portal" => "seed-map.names.loot-portal",
        "abandoned_camp_barrel" => "seed-map.names.loot-camp-barrel",
        "abandoned_camp_common_chest" => "seed-map.names.loot-camp-common",
        "abandoned_camp_special_chest" => "seed-map.names.loot-camp-special",
        "abandoned_camp_treasure_chest" => "seed-map.names.loot-camp-treasure",
        "abandoned_camp_secret_chest" => "seed-map.names.loot-camp-secret",
        _ => return None,
    })
}
