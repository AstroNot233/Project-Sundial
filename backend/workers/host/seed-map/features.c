// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#include "renderer.h"
#include "finders.h"
#include "features/end_city.h"

enum {
    AXOLOTL_FEATURE_VILLAGE = 1 << 0,
    AXOLOTL_FEATURE_OUTPOST = 1 << 1,
    AXOLOTL_FEATURE_SHIPWRECK = 1 << 2,
    AXOLOTL_FEATURE_MONUMENT = 1 << 3,
    AXOLOTL_FEATURE_MANSION = 1 << 4,
    AXOLOTL_FEATURE_ANCIENT_CITY = 1 << 5,
    AXOLOTL_FEATURE_TRAIL_RUINS = 1 << 6,
    AXOLOTL_FEATURE_TRIAL_CHAMBERS = 1 << 7,
    AXOLOTL_FEATURE_RUINED_PORTAL = 1 << 8,
    AXOLOTL_FEATURE_STRONGHOLD = 1 << 9,
    AXOLOTL_FEATURE_SLIME_CHUNK = 1 << 10,
    AXOLOTL_FEATURE_DESERT_PYRAMID = 1 << 11,
    AXOLOTL_FEATURE_JUNGLE_TEMPLE = 1 << 12,
    AXOLOTL_FEATURE_SWAMP_HUT = 1 << 13,
    AXOLOTL_FEATURE_IGLOO = 1 << 14,
    AXOLOTL_FEATURE_OCEAN_RUIN = 1 << 15,
    AXOLOTL_FEATURE_BURIED_TREASURE = 1 << 16,
    AXOLOTL_FEATURE_MINESHAFT = 1 << 17,
    AXOLOTL_FEATURE_DESERT_WELL = 1 << 18,
    AXOLOTL_FEATURE_GEODE = 1 << 19,
    AXOLOTL_FEATURE_FORTRESS = 1 << 20,
    AXOLOTL_FEATURE_BASTION = 1 << 21,
    AXOLOTL_FEATURE_END_CITY = 1 << 22,
    AXOLOTL_FEATURE_END_GATEWAY = 1 << 23,
    AXOLOTL_FEATURE_ABANDONED_CAMP = 1 << 24,
    AXOLOTL_FEATURE_NETHER_FOSSIL = 1 << 25,
};

typedef struct AxolotlStructureDefinition {
    int type;
    uint32_t flag;
} AxolotlStructureDefinition;

static const AxolotlStructureDefinition AXOLOTL_STRUCTURES[] = {
    {Village, AXOLOTL_FEATURE_VILLAGE},
    {Outpost, AXOLOTL_FEATURE_OUTPOST},
    {Shipwreck, AXOLOTL_FEATURE_SHIPWRECK},
    {Monument, AXOLOTL_FEATURE_MONUMENT},
    {Mansion, AXOLOTL_FEATURE_MANSION},
    {Ancient_City, AXOLOTL_FEATURE_ANCIENT_CITY},
    {Trail_Ruins, AXOLOTL_FEATURE_TRAIL_RUINS},
    {Trial_Chambers, AXOLOTL_FEATURE_TRIAL_CHAMBERS},
    {Ruined_Portal, AXOLOTL_FEATURE_RUINED_PORTAL},
    {Ruined_Portal_N, AXOLOTL_FEATURE_RUINED_PORTAL},
    {Desert_Pyramid, AXOLOTL_FEATURE_DESERT_PYRAMID},
    {Jungle_Temple, AXOLOTL_FEATURE_JUNGLE_TEMPLE},
    {Swamp_Hut, AXOLOTL_FEATURE_SWAMP_HUT},
    {Igloo, AXOLOTL_FEATURE_IGLOO},
    {Ocean_Ruin, AXOLOTL_FEATURE_OCEAN_RUIN},
    {Treasure, AXOLOTL_FEATURE_BURIED_TREASURE},
    {Mineshaft, AXOLOTL_FEATURE_MINESHAFT},
    {Desert_Well, AXOLOTL_FEATURE_DESERT_WELL},
    {Geode, AXOLOTL_FEATURE_GEODE},
    {Fortress, AXOLOTL_FEATURE_FORTRESS},
    {Bastion, AXOLOTL_FEATURE_BASTION},
    {End_City, AXOLOTL_FEATURE_END_CITY},
    {End_Gateway, AXOLOTL_FEATURE_END_GATEWAY},
    {Abandoned_Camp, AXOLOTL_FEATURE_ABANDONED_CAMP},
    {Nether_Fossil, AXOLOTL_FEATURE_NETHER_FOSSIL},
};

static int add_feature(
    AxolotlSeedMapFeature *out,
    size_t out_len,
    size_t *count,
    int x,
    int z,
    uint32_t kind,
    uint8_t approximate,
    int8_t end_ship
) {
    if (*count >= out_len) return 0;
    out[*count].x = x;
    out[*count].z = z;
    out[*count].kind = kind;
    out[*count].approximate = approximate;
    out[*count].end_ship = end_ship;
    *count += 1;
    return 1;
}

static int8_t axolotl_end_city_has_ship(uint64_t seed, int block_x, int block_z) {
    Piece pieces[END_CITY_PIECES_MAX];
    const int count = getEndCityPieces(pieces, seed, block_x >> 4, block_z >> 4);
    for (int index = 0; index < count; index++) {
        if (pieces[index].type == END_SHIP) return 1;
    }
    return 0;
}

size_t axolotl_seed_map_find_features(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t dimension,
    int32_t min_x,
    int32_t min_z,
    int32_t max_x,
    int32_t max_z,
    uint32_t feature_mask,
    AxolotlSeedMapFeature *out,
    size_t out_len
) {
    if (!out || out_len == 0) return 0;
    Generator generator;
    setupGenerator(&generator, minecraft_version, generator_flags);
    applySeed(&generator, dimension, seed);
    SurfaceNoise end_surface_noise;
    if (dimension == DIM_END) initSurfaceNoise(&end_surface_noise, DIM_END, seed);
    BlendedNoise nether_terrain;
    if (dimension == DIM_NETHER && (feature_mask & AXOLOTL_FEATURE_NETHER_FOSSIL))
        initBlendedNoise(&nether_terrain, seed, DIM_NETHER);

    size_t count = 0;
    for (size_t index = 0; index < sizeof(AXOLOTL_STRUCTURES) / sizeof(AXOLOTL_STRUCTURES[0]); index++) {
        const AxolotlStructureDefinition definition = AXOLOTL_STRUCTURES[index];
        if (!(feature_mask & definition.flag)) continue;

        StructureConfig config;
        if (!getStructureConfig(definition.type, minecraft_version, &config)) continue;
        if (config.dim != dimension || config.regionSize <= 0) continue;

        const int region_span = config.regionSize * 16;
        const int min_region_x = min_x >= 0 ? min_x / region_span : (min_x - region_span + 1) / region_span;
        const int min_region_z = min_z >= 0 ? min_z / region_span : (min_z - region_span + 1) / region_span;
        const int max_region_x = max_x >= 0 ? max_x / region_span : (max_x - region_span + 1) / region_span;
        const int max_region_z = max_z >= 0 ? max_z / region_span : (max_z - region_span + 1) / region_span;

        for (int region_x = min_region_x; region_x <= max_region_x; region_x++) {
            for (int region_z = min_region_z; region_z <= max_region_z; region_z++) {
                Pos position;
                if (!getStructurePos(definition.type, minecraft_version, seed, region_x, region_z, &position)) continue;
                if (definition.type == Nether_Fossil) {
                    StructureVariant variant;
                    if (!getVariant(&variant, Nether_Fossil, minecraft_version, seed, position.x, position.z, -1) ||
                        !isViableNetherFossilTerrain(position.x >> 4, position.z >> 4, &variant, &nether_terrain, minecraft_version))
                        continue;
                    position.x += variant.x;
                    position.z += variant.z;
                    if (!isViableFeatureBiome(minecraft_version, Nether_Fossil,
                            getBiomeAt(&generator, 4, position.x >> 2, variant.y >> 2, position.z >> 2)))
                        continue;
                }
                if (position.x < min_x || position.x > max_x || position.z < min_z || position.z > max_z) continue;
                if (definition.type != Nether_Fossil &&
                    !isViableStructurePos(definition.type, &generator, position.x, position.z, 0)) continue;
                if (definition.type == End_City &&
                    !isViableEndCityTerrain(&generator, &end_surface_noise, position.x, position.z))
                    continue;
                if (dimension == DIM_OVERWORLD && minecraft_version >= MC_1_18 &&
                    !isViableStructureTerrain(definition.type, &generator, position.x, position.z))
                    continue;
                const int8_t end_ship = definition.type == End_City
                    ? axolotl_end_city_has_ship(seed, position.x, position.z)
                    : -1;
                if (!add_feature(
                        out, out_len, &count, position.x, position.z,
                        definition.flag, 0, end_ship)) return count;
            }
        }
    }

    if (dimension == DIM_OVERWORLD && feature_mask & AXOLOTL_FEATURE_STRONGHOLD) {
        StrongholdIter stronghold;
        initFirstStronghold(&stronghold, minecraft_version, seed);
        for (int index = 0; index < 32; index++) {
            if (nextStronghold(&stronghold, &generator) <= 0) break;
            if (stronghold.pos.x >= min_x && stronghold.pos.x <= max_x && stronghold.pos.z >= min_z && stronghold.pos.z <= max_z) {
                if (!add_feature(
                        out, out_len, &count, stronghold.pos.x, stronghold.pos.z,
                        AXOLOTL_FEATURE_STRONGHOLD, 0, -1)) return count;
            }
        }
    }

    if (dimension == DIM_OVERWORLD && feature_mask & AXOLOTL_FEATURE_SLIME_CHUNK) {
        const int min_chunk_x = min_x >= 0 ? min_x / 16 : (min_x - 15) / 16;
        const int min_chunk_z = min_z >= 0 ? min_z / 16 : (min_z - 15) / 16;
        const int max_chunk_x = max_x >= 0 ? max_x / 16 : (max_x - 15) / 16;
        const int max_chunk_z = max_z >= 0 ? max_z / 16 : (max_z - 15) / 16;
        for (int chunk_x = min_chunk_x; chunk_x <= max_chunk_x; chunk_x++) {
            for (int chunk_z = min_chunk_z; chunk_z <= max_chunk_z; chunk_z++) {
                if (!isSlimeChunk(seed, chunk_x, chunk_z)) continue;
                if (!add_feature(
                        out, out_len, &count, chunk_x * 16 + 8, chunk_z * 16 + 8,
                        AXOLOTL_FEATURE_SLIME_CHUNK, 0, -1)) return count;
            }
        }
    }

    return count;
}

int axolotl_seed_map_get_spawn(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t *x,
    int32_t *z
) {
    if (!x || !z) return -1;
    Generator generator;
    setupGenerator(&generator, minecraft_version, generator_flags);
    applySeed(&generator, DIM_OVERWORLD, seed);
    Pos position = estimateSpawn(&generator, NULL);
    *x = position.x;
    *z = position.z;
    return 0;
}

uint32_t axolotl_seed_map_structure_mask(int32_t mc, int32_t dimension) {
    uint32_t mask = dimension == DIM_OVERWORLD ? AXOLOTL_FEATURE_SLIME_CHUNK : 0;
    if (dimension == DIM_OVERWORLD && mc >= MC_B1_8) mask |= AXOLOTL_FEATURE_STRONGHOLD;
    for (size_t i = 0; i < sizeof(AXOLOTL_STRUCTURES) / sizeof(AXOLOTL_STRUCTURES[0]); i++) {
        StructureConfig config;
        if (getStructureConfig(AXOLOTL_STRUCTURES[i].type, mc, &config) && config.dim == dimension) mask |= AXOLOTL_STRUCTURES[i].flag;
    }
    return mask;
}
