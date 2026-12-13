// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Biome probes, ore candidates and surface heights from the original seed map bridge.

#include "renderer.h"
#include "generator.h"
#include "finders.h"
#include "features/ore.h"
#include "terrainnoise.h"

#include <stdlib.h>
int32_t axolotl_seed_map_biome_at(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t dimension,
    int32_t x,
    int32_t y,
    int32_t z
) {
    Generator generator;
    setupGenerator(&generator, minecraft_version, generator_flags);
    applySeed(&generator, dimension, seed);
    return getBiomeAt(&generator, 1, x, y, z);
}

static const int ore_groups[][7] = {
        {DiamondOre, BuriedDiamondOre, LargeDiamondOre, MediumDiamondOre, -1},
        {IronOre, UpperIronOre, MiddleIronOre, SmallIronOre, -1},
        {-1}, {CopperOre, LargeCopperOre, -1}, {-1},
        {GoldOre, ExtraGoldOre, LowerGoldOre, -1},
        {RedstoneOre, LowerRedstoneOre, -1}, {LapisOre, BuriedLapisOre, -1},
        {CoalOre, UpperCoalOre, LowerCoalOre, -1}, {LargeDebrisOre, SmallDebrisOre, -1},
        {EmeraldOre, -1}, {NetherQuartzOre, DeltasQuartzOre, -1}, {NetherGoldOre, DeltasGoldOre, -1},
        {AndesiteOre, LowerAndesiteOre, UpperAndesiteOre, -1},
        {DioriteOre, LowerDioriteOre, UpperDioriteOre, -1},
        {GraniteOre, LowerGraniteOre, UpperGraniteOre, -1},
        {DirtOre, -1}, {GravelOre, NetherGravelOre, -1}, {InfestedOre, -1},
        {DeepslateOre, -1}, {TuffOre, -1}, {ClayOre, -1},
        {BlackstoneOre, -1}, {MagmaOre, -1}, {SoulSandOre, -1},
    };

static size_t scan_ores_cancellable(
    uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t cx, int32_t cz, int32_t kind, int32_t *xyz, size_t capacity,
    uint64_t request_id, int32_t (*canceled)(uint64_t)
) {
    if (!xyz || capacity == 0 || mc < MC_1_13) return 0;
    Generator g;
    setupGenerator(&g, mc, flags);
    applySeed(&g, dimension, seed);
    size_t count = 0;
    if (kind == 2 || kind == 4) {
        if (dimension != DIM_OVERWORLD || mc < MC_1_18) return 0;
        OreVeinParameters noise;
        if (!initOreVeinNoise(&noise, seed, mc)) return 0;
        const int copper = kind == 4;
        for (int y = copper ? 0 : -60; y <= (copper ? 50 : -8); y++) {
            if (canceled && canceled(request_id)) return count;
            for (int x = cx * 16; x < cx * 16 + 16; x++) {
                for (int z = cz * 16; z < cz * 16 + 16; z++) {
                    const int block = getOreVeinBlockAt(x, y, z, &noise);
                    if (block != (copper ? COPPER_ORE : IRON_ORE) && block != (copper ? RAW_COPPER_BLOCK : RAW_IRON_BLOCK)) continue;
                    if (count == capacity) return count;
                    xyz[count * 3] = x; xyz[count * 3 + 1] = y; xyz[count * 3 + 2] = z;
                    count++;
                }
            }
        }
        return count;
    }
    if (kind < 0 || kind >= (int)(sizeof(ore_groups) / sizeof(ore_groups[0]))) return 0;
    SurfaceNoise sn;
    initSurfaceNoise(&sn, dimension, seed);
    int biome = getBiomeForOreGen(&g, cx, cz, 64);
    for (int index = 0; index < 7 && ore_groups[kind][index] >= 0; index++) {
        if (canceled && canceled(request_id)) return count;
        OreConfig config;
        if (!getOreConfig(ore_groups[kind][index], mc, biome, &config) || config.dim != dimension) continue;
        Pos3List positions;
        if (!canceled) positions = generateOres(&g, &sn, config, cx, cz);
        else {
            uint64_t population_seed = getPopulationSeed(mc, seed, cx * 16, cz * 16);
            RandomSource random = {.type = mc <= MC_1_17 ? JAVA_RANDOM : XOROSHIRO_J};
            absSetSeed(&random, population_seed + config.index + 10000 * config.step);
            int repeats = config.repeatCount;
            if (config.oreType == LargeDiamondOre || config.oreType == UpperAndesiteOre ||
                config.oreType == UpperDioriteOre || config.oreType == UpperGraniteOre)
                repeats = absNextFloat(&random) < 1.0F / config.repeatCount;
            createPos3List(&positions, 1024);
            for (int repeat = 0; repeat < repeats; repeat++) {
                if (canceled(request_id)) { freePos3List(&positions); return count; }
                Pos3 base = generateBaseOrePosition(mc, config, cx, cz, &random);
                int ore_biome = getBiomeAt(&g, 1, base.x, base.y, base.z);
                if (isViableOreBiome(mc, config.oreType, ore_biome))
                    generateOrePositions(&g, &sn, config, base, &random, &positions);
            }
        }
        for (int i = 0; i < positions.size && count < capacity; i++) {
            xyz[count * 3] = positions.pos3s[i].x;
            xyz[count * 3 + 1] = positions.pos3s[i].y;
            xyz[count * 3 + 2] = positions.pos3s[i].z;
            count++;
        }
        freePos3List(&positions);
        if (count == capacity) break;
    }
    return count;
}

size_t axolotl_seed_map_scan_ores(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t cx, int32_t cz, int32_t kind, int32_t *xyz, size_t capacity) {
    return scan_ores_cancellable(seed, mc, flags, dimension, cx, cz, kind, xyz, capacity, 0, NULL);
}

size_t axolotl_seed_map_scan_ores_cancellable(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t cx, int32_t cz, int32_t kind, int32_t *xyz, size_t capacity,
    uint64_t request_id, int32_t (*canceled)(uint64_t)) {
    return scan_ores_cancellable(seed, mc, flags, dimension, cx, cz, kind, xyz, capacity, request_id, canceled);
}

int axolotl_seed_map_surface_heights(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t x,
    int32_t z,
    int32_t width,
    int32_t height,
    float *out
) {
    if (!out || width <= 0 || height <= 0) return -1;
    Generator generator;
    setupGenerator(&generator, minecraft_version, generator_flags);
    applySeed(&generator, DIM_OVERWORLD, seed);
    SurfaceNoise surface_noise;
    initSurfaceNoise(&surface_noise, DIM_OVERWORLD, seed);
    return mapApproxHeight(out, NULL, &generator, &surface_noise, x, z, width, height);
}

int32_t axolotl_seed_map_capability(int32_t mc, int32_t capability, int32_t value) {
    if (capability == 0) return biomeExists(mc, value);
    if (capability == 1) return (int32_t)axolotl_seed_map_structure_mask(mc, value);
    if (capability == 3) {
        if (!axolotl_seed_map_supports_underground(mc, value)) return 0;
        enum { TERRAIN_LAYER = 1, CAVE_LAYER = 2, CANYON_LAYER = 4 };
        return TERRAIN_LAYER | CAVE_LAYER | (value == DIM_OVERWORLD ? CANYON_LAYER : 0);
    }
    if (capability == 2 && value >= 0 && value < 25) {
        if (value == 2 || value == 4) return mc >= MC_1_18;
        for (int i = 0; i < 7 && ore_groups[value][i] >= 0; i++) {
            OreConfig config;
            if (getOreConfig(ore_groups[value][i], mc, plains, &config)) return 1;
        }
    }
    return 0;
}
