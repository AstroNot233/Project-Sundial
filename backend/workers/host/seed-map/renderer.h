// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#include <stdint.h>
#include <stddef.h>

int32_t axolotl_seed_map_java_version(int32_t version);
int axolotl_seed_map_render(uint64_t seed, int32_t version, int32_t flags,
    int32_t dimension, int32_t x, int32_t z, int32_t scale, int32_t width,
    int32_t height, int32_t elevation, int32_t terrain, int32_t contours,
    uint8_t *ids, uint8_t *rgb, size_t rgb_len);

typedef struct AxolotlSeedMapFeature {
    int32_t x;
    int32_t z;
    uint32_t kind;
    uint8_t approximate;
    int8_t end_ship;
} AxolotlSeedMapFeature;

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
);
int axolotl_seed_map_get_spawn(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t *x,
    int32_t *z
);

char *axolotl_seed_map_structure_details(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t x, int32_t z, uint32_t feature, int32_t container);
char *axolotl_seed_map_generate_loot(const char *table_json, size_t table_len, uint64_t seed, int32_t mc);
void axolotl_seed_map_free_result(char *result);

uint32_t axolotl_seed_map_structure_mask(int32_t mc, int32_t dimension);
int32_t axolotl_seed_map_capability(int32_t mc, int32_t capability, int32_t value);
int32_t axolotl_seed_map_supports_underground(int32_t mc, int32_t dimension);
int32_t axolotl_seed_map_biome_at(uint64_t seed, int32_t minecraft_version, int32_t generator_flags,
    int32_t dimension, int32_t x, int32_t y, int32_t z);
size_t axolotl_seed_map_scan_ores(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t cx, int32_t cz, int32_t kind, int32_t *xyz, size_t capacity);
size_t axolotl_seed_map_scan_ores_cancellable(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t cx, int32_t cz, int32_t kind, int32_t *xyz, size_t capacity, uint64_t request_id,
    int32_t (*canceled)(uint64_t));
int axolotl_seed_map_surface_heights(uint64_t seed, int32_t minecraft_version, int32_t generator_flags,
    int32_t x, int32_t z, int32_t width, int32_t height, float *out);
int32_t axolotl_seed_map_underground_volume(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t x, int32_t z, int32_t y, int32_t width, int32_t height, uint8_t *blocks, uint64_t length);
int32_t axolotl_seed_map_underground_volume_surface(uint64_t seed, int32_t mc, int32_t flags,
    int32_t dimension, int32_t x, int32_t z, int32_t y, int32_t width, int32_t height, uint8_t *blocks,
    uint64_t length, int32_t *surface_heights);
int32_t axolotl_seed_map_underground_chunk(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t x, int32_t z, uint8_t *blocks, uint64_t length, int32_t *surface_heights,
    uint64_t request_id, int32_t (*canceled)(uint64_t));
int32_t axolotl_seed_map_underground(uint64_t seed, int32_t mc, int32_t flags, int32_t dimension,
    int32_t x, int32_t z, int32_t scale, int32_t width, int32_t height, int32_t y, uint32_t layers,
    uint8_t *rgba, uint64_t length);
