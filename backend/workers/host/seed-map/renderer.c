// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#include "renderer.h"
#include "generator.h"
#include "util.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

static float axolotl_clamp(float value, float low, float high);

/* Sample coarse Overworld pixels at the centre of their block cell while
 * retaining the same 3D Voronoi surface lookup used by scale=1. Without
 * this, scale=16+ reads the raw noise point directly and can select a
 * different vertical biome layer at tile boundaries. */
static void axolotl_gen_surface_biomes(
    int *out,
    const Generator *generator,
    int32_t x,
    int32_t z,
    int32_t scale,
    int32_t width,
    int32_t height,
    int32_t elevation
) {
    const int32_t y = elevation;
    for (int row = 0; row < height; row++) {
        for (int column = 0; column < width; column++) {
            const int block_x = x * scale + column * scale + scale / 2;
            const int block_z = z * scale + row * scale + scale / 2;
            int x4, y4, z4;
            voronoiAccess3D(generator->sha, block_x, y, block_z, &x4, &y4, &z4);
            out[(size_t)row * width + column] =
                sampleBiomeNoise(&generator->bn, NULL, x4, y4, z4, NULL, 0);
        }
    }
}

static int axolotl_map_approx_height(
    float *heights,
    const Generator *generator,
    const SurfaceNoise *surface_noise,
    int x,
    int z,
    int width,
    int height,
    int sparse
) {
    if (generator->dim != DIM_OVERWORLD || generator->mc < MC_1_18 ||
        (generator->bn.nptype != -1 && generator->bn.nptype != NP_DEPTH)) {
        return mapApproxHeight(
            heights, NULL, generator, surface_noise, x, z, width, height);
    }

    const uint32_t flags = SAMPLE_NO_BIOME | (sparse ? SAMPLE_NO_SHIFT : 0);
    for (int row = 0; row < height; row++) {
        for (int column = 0; column < width; column++) {
            int64_t noise_parameters[6];
            sampleBiomeNoise(
                &generator->bn, noise_parameters, x + column, 0, z + row, NULL, flags);
            heights[(size_t)row * width + column] =
                (float)noise_parameters[NP_DEPTH] / 76.0f;
        }
    }
    return 0;
}

int32_t axolotl_seed_map_java_version(int32_t version) {
    switch (version) {
        case -10700: return MC_B1_7;
        case -10800: return MC_B1_8;
        case 10000: return MC_1_0_0;
        case 10100: return MC_1_1_0;
        case 10205: return MC_1_2_5;
        case 10302: return MC_1_3_2;
        case 10407: return MC_1_4_7;
        case 10502: return MC_1_5_2;
        case 10604: return MC_1_6_4;
        case 10710: return MC_1_7_10;
        case 10809: return MC_1_8_9;
        case 10904: return MC_1_9_4;
        case 11002: return MC_1_10_2;
        case 11102: return MC_1_11_2;
        case 11202: return MC_1_12_2;
        case 11302: return MC_1_13_2;
        case 11404: return MC_1_14_4;
        case 11502: return MC_1_15_2;
        case 11601: return MC_1_16_1;
        case 11605: return MC_1_16_5;
        case 11701: return MC_1_17_1;
        case 11802: return MC_1_18_2;
        case 11902: return MC_1_19_2;
        case 11904: return MC_1_19_4;
        case 12006: return MC_1_20_6;
        case 12101: return MC_1_21_1;
        case 12103: return MC_1_21_3;
        case 12104: return MC_1_21_4;
        case 12105: return MC_1_21_5;
        case 12106: return MC_1_21_6;
        case 12109: return MC_1_21_9;
        case 12111: return MC_1_21_11;
        case 260100: return MC_26_1;
        case 260200: return MC_26_2;
        case 260300: return MC_26_3;
        case 260102: return MC_26_1;
        case 12000: return MC_1_20_6;
        case 11800: return MC_1_18_2;
        case 11700: return MC_1_17_1;
        case 11600: return MC_1_16_5;
        case 11500: return MC_1_15_2;
        case 11400: return MC_1_14_4;
        case 11300: return MC_1_13_2;
        case 11200: return MC_1_12_2;
        case 11100: return MC_1_11_2;
        case 11000: return MC_1_10_2;
        case 10900: return MC_1_9_4;
        case 10800: return MC_1_8_9;
        case 10700: return MC_1_7_10;
        case 10600: return MC_1_6_4;
        case 10500: return MC_1_5_2;
        case 10400: return MC_1_4_7;
        case 10300: return MC_1_3_2;
        case 10200: return MC_1_2_5;
        default: return MC_UNDEF;
    }
}

static const unsigned char AXOLOTL_END_VOID[3] = {0x4B, 0x4B, 0xAB};

static int axolotl_smooth_height_grid(
    float *grid,
    int width,
    int height,
    int passes
) {
    float *scratch = malloc((size_t)width * (size_t)height * sizeof(float));
    if (!scratch) return -1;
    for (int pass = 0; pass < passes; pass++) {
        for (int row = 0; row < height; row++) {
            const int offset = row * width;
            for (int column = 0; column < width; column++) {
                const float west = grid[offset + (column > 0 ? column - 1 : 0)];
                const float east = grid[offset + (column < width - 1 ? column + 1 : width - 1)];
                scratch[offset + column] =
                    (west + 2.0f * grid[offset + column] + east) * 0.25f;
            }
        }
        for (int row = 0; row < height; row++) {
            const int north = (row > 0 ? row - 1 : 0) * width;
            const int offset = row * width;
            const int south = (row < height - 1 ? row + 1 : height - 1) * width;
            for (int column = 0; column < width; column++) {
                grid[offset + column] =
                    (scratch[north + column] + 2.0f * scratch[offset + column] +
                        scratch[south + column]) *
                    0.25f;
            }
        }
    }
    free(scratch);
    return 0;
}

/*
 * The End uses the game's density noise to distinguish real island surface
 * from void. Like the reference map, the height grid is smoothed before slope
 * lighting so surface noise does not make the broad, flat islands look hilly.
 */
static void axolotl_render_end(
    uint8_t *rgb,
    const Generator *generator,
    const SurfaceNoise *surface_noise,
    int32_t x,
    int32_t z,
    int32_t scale,
    int32_t width,
    int32_t height,
    int32_t contours
) {
    if (scale > 4) return;
    const int passes = scale == 1 ? 3 : 1;
    const int padding = passes + 1;
    const int grid_width = width + 2 * padding;
    const int grid_height = height + 2 * padding;
    float *heights = malloc((size_t)grid_width * (size_t)grid_height * sizeof(float));
    if (!heights) return;
    uint8_t *land = malloc((size_t)width * (size_t)height);
    if (!land) {
        free(heights);
        return;
    }
    if (mapEndSurfaceHeight(
            heights, &generator->en, surface_noise,
            x - padding, z - padding, grid_width, grid_height, scale, 0) != 0) {
        free(land);
        free(heights);
        return;
    }
    for (int row = 0; row < height; row++) {
        for (int column = 0; column < width; column++) {
            land[(size_t)row * width + column] =
                heights[(row + padding) * grid_width + column + padding] > 4.0f;
        }
    }
    if (axolotl_smooth_height_grid(heights, grid_width, grid_height, passes) != 0) {
        free(land);
        free(heights);
        return;
    }
    for (int row = 0; row < height; row++) {
        for (int column = 0; column < width; column++) {
            const size_t index = (size_t)row * (size_t)width + (size_t)column;
            uint8_t *pixel = rgb + index * 3;
            if (!land[index]) {
                memcpy(pixel, AXOLOTL_END_VOID, 3);
                continue;
            }
            const int grid_row = row + padding;
            const int grid_column = column + padding;
            const int surface = (int)floorf(heights[grid_row * grid_width + grid_column]);
            const int west = (int)floorf(heights[grid_row * grid_width + grid_column - 1]);
            const int north = (int)floorf(heights[(grid_row - 1) * grid_width + grid_column]);
            const int northwest =
                (int)floorf(heights[(grid_row - 1) * grid_width + grid_column - 1]);
            float factor = 1.0f;
            if (contours && (surface / 16 != west / 16 || surface / 16 != north / 16)) {
                factor = 0.15f;
            } else {
                const int slope = 3 * surface - west - north - northwest;
                if (slope != 0) {
                    const float delta = axolotl_clamp((float)slope / 16.0f, -0.3f, 0.3f);
                    factor = 1.0f + delta + (delta > 0.0f ? 0.1f : -0.1f);
                    if (factor < 0.72f) factor = 0.72f;
                }
            }
            for (int channel = 0; channel < 3; channel++) {
                pixel[channel] =
                    (uint8_t)axolotl_clamp((float)pixel[channel] * factor, 0.0f, 255.0f);
            }
        }
    }
    free(land);
    free(heights);
}

static int axolotl_block_height(
    const float *grid,
    int grid_width,
    int grid_height,
    int column,
    int row
) {
    if (column < 0) column = 0;
    if (row < 0) row = 0;
    if (column > grid_width - 1) column = grid_width - 1;
    if (row > grid_height - 1) row = grid_height - 1;
    return (int)floorf(grid[row * grid_width + column]);
}

static float axolotl_clamp(float value, float low, float high) {
    if (value < low) return low;
    if (value > high) return high;
    return value;
}

/*
 * Minecraft maps compare each cell with its northwestern neighbours and use
 * discrete brightness levels for the slope. The reference map applies the
 * same rule to its cubiomes height grid, including 16-block contour bands.
 */
static void axolotl_shade_height_map(
    uint8_t *rgb,
    int32_t width,
    int32_t height,
    int32_t contours,
    const float *grid,
    int grid_width,
    int grid_height,
    int grid_origin_column,
    int grid_origin_row,
    int numerator,
    int denominator
) {
    for (int row = 0; row < height; row++) {
        const int cell_row =
            grid_origin_row + (int)(((int64_t)row * numerator) / denominator);
        for (int column = 0; column < width; column++) {
            const int cell_column =
                grid_origin_column + (int)(((int64_t)column * numerator) / denominator);
            const size_t index = (size_t)row * (size_t)width + (size_t)column;
            const int here =
                axolotl_block_height(grid, grid_width, grid_height, cell_column, cell_row);
            const int west =
                axolotl_block_height(grid, grid_width, grid_height, cell_column - 1, cell_row);
            const int north =
                axolotl_block_height(grid, grid_width, grid_height, cell_column, cell_row - 1);
            const int northwest =
                axolotl_block_height(grid, grid_width, grid_height, cell_column - 1, cell_row - 1);
            float factor = 1.0f;
            if (contours) {
                const int band = here / 16;
                if (band != west / 16 || band != north / 16) factor = 0.15f;
            }
            if (factor == 1.0f) {
                const int slope = 3 * here - west - north - northwest;
                if (slope != 0) {
                    const float delta = axolotl_clamp((float)slope / 16.0f, -0.3f, 0.3f);
                    factor = 1.0f + delta + (delta > 0.0f ? 0.1f : -0.1f);
                    if (factor < 0.72f) factor = 0.72f;
                }
            }
            uint8_t *pixel = rgb + index * 3;
            const int strongest = pixel[0] > pixel[1]
                ? (pixel[0] > pixel[2] ? pixel[0] : pixel[2])
                : (pixel[1] > pixel[2] ? pixel[1] : pixel[2]);
            if (factor < 1.0f && strongest > 25 && strongest - strongest * factor < 25)
                factor = (strongest - 25.0f) / strongest;
            for (int channel = 0; channel < 3; channel++) {
                const float shaded = (float)pixel[channel] * factor;
                pixel[channel] = (uint8_t)axolotl_clamp(shaded, 0.0f, 255.0f);
            }
        }
    }
}

/*
 * Far-zoom tiles cover too many blocks for the contiguous 1:4 height map, so
 * relief comes from a sparse grid sampled point by point at each cell
 * center. The grid stays coarse enough to keep far tiles interactive.
 */
static int axolotl_fill_sparse_height_grid(
    const Generator *generator,
    const SurfaceNoise *surface_noise,
    int64_t min_block_x,
    int64_t min_block_z,
    int64_t span_blocks,
    int grid,
    float *out
) {
    // The first row and column need the previous tile's height samples.
    for (int row = -1; row < grid; row++) {
        const int64_t block_z =
            min_block_z + (int64_t)floor((double)span_blocks * (2 * row + 1) / (2 * grid));
        for (int column = -1; column < grid; column++) {
            const int64_t block_x =
                min_block_x + (int64_t)floor((double)span_blocks * (2 * column + 1) / (2 * grid));
            if (axolotl_map_approx_height(
                    out + (size_t)(row + 1) * (grid + 1) + column + 1, generator, surface_noise,
                    (int)(block_x >> 2), (int)(block_z >> 2), 1, 1, 1) != 0) {
                return -1;
            }
        }
    }
    return 0;
}

int axolotl_seed_map_render(
    uint64_t seed,
    int32_t minecraft_version,
    int32_t generator_flags,
    int32_t dimension,
    int32_t x,
    int32_t z,
    int32_t scale,
    int32_t width,
    int32_t height,
    int32_t elevation,
    int32_t terrain,
    int32_t contours,
    uint8_t *ids,
    uint8_t *rgb,
    size_t rgb_len
) {
    if (!rgb || width <= 0 || height <= 0 || scale <= 0) return -1;
    if (rgb_len < (size_t)width * (size_t)height * 3) return -2;
    const int32_t render_elevation = elevation;

    Generator generator;
    setupGenerator(&generator, minecraft_version, generator_flags);
    applySeed(&generator, dimension, seed);

    Range range = {
        .scale = scale,
        .x = x,
        .z = z,
        .sx = width,
        .sz = height,
        // Cubiomes uses block Y at scale 1, quart Y at coarser scales.
        .y = scale == 1 ? render_elevation : (int)floor(render_elevation / 4.0),
        .sy = 1,
    };
    int *biomes = allocCache(&generator, range);
    if (!biomes) return -3;
    int result;
    if (dimension == DIM_OVERWORLD && minecraft_version >= MC_1_18) {
        /* Use the same surface/Voronoi path at every coarse scale. */
        axolotl_gen_surface_biomes(
            biomes, &generator, x, z, scale, width, height, render_elevation);
        result = 0;
    } else {
        result = genBiomes(&generator, biomes, range);
    }
    if (result != 0) {
        free(biomes);
        return result;
    }

    unsigned char colors[256][3];
    initBiomeColors(colors);
    biomesToImage(rgb, colors, biomes, width, height, 1, 2);

    for (size_t i = 0; i < (size_t)width * height; i++) ids[i] = (uint8_t)biomes[i];

    const int64_t min_block_x = (int64_t)x * scale;
    const int64_t min_block_z = (int64_t)z * scale;
    if (terrain && dimension == DIM_END) {
        SurfaceNoise surface_noise;
        initSurfaceNoise(&surface_noise, DIM_END, seed);
        axolotl_render_end(
            rgb, &generator, &surface_noise,
            x, z, scale, width, height, contours);
    }

    if (terrain && dimension == DIM_OVERWORLD) {
        SurfaceNoise surface_noise;
        initSurfaceNoise(&surface_noise, DIM_OVERWORLD, seed);
        if (scale <= 4) {
            const int grid_x =
                (int)(min_block_x >= 0 ? min_block_x / 4 : (min_block_x - 3) / 4) - 1;
            const int grid_z =
                (int)(min_block_z >= 0 ? min_block_z / 4 : (min_block_z - 3) / 4) - 1;
            const int grid_width = (width * scale) / 4 + 3;
            const int grid_height = (height * scale) / 4 + 3;
            float *heights =
                malloc((size_t)grid_width * (size_t)grid_height * sizeof(float));
            if (heights) {
                if (axolotl_map_approx_height(
                        heights, &generator, &surface_noise,
                        grid_x, grid_z, grid_width, grid_height, 0) == 0) {
                    axolotl_shade_height_map(
                        rgb, width, height, contours,
                        heights, grid_width, grid_height, 1, 1, scale, 4);
                }
                free(heights);
            }
        } else {
            const int grid = scale == 16 ? 96 : 64;
            float *heights = malloc((size_t)(grid + 1) * (grid + 1) * sizeof(float));
            if (heights) {
                if (axolotl_fill_sparse_height_grid(
                        &generator, &surface_noise, min_block_x, min_block_z,
                        (int64_t)width * scale, grid, heights) == 0) {
                    axolotl_shade_height_map(
                        rgb, width, height, contours,
                        heights, grid + 1, grid + 1, 1, 1, grid, width);
                }
                free(heights);
            }
        }
    }
    free(biomes);

    return 0;
}
