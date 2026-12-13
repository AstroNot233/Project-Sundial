// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#include "renderer.h"
#include "ancient_city_layout.h"
#include "ops.h"
#include "loot/cjson/cJSON.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

// Keep both MIT notices in the distributed native image.
const char axlauncher_seed_map_license[] =
    "MIT License\n"
    "\n"
    "Copyright (c) 2020 Cubitect\n"
    "Copyright (c) 2009-2017 Dave Gamble and cJSON contributors\n"
    "\n"
    "Permission is hereby granted, free of charge, to any person obtaining a copy\n"
    "of this software and associated documentation files (the \"Software\"), to deal\n"
    "in the Software without restriction, including without limitation the rights\n"
    "to use, copy, modify, merge, publish, distribute, sublicense, and/or sell\n"
    "copies of the Software, and to permit persons to whom the Software is\n"
    "furnished to do so, subject to the following conditions:\n"
    "\n"
    "The above copyright notice and this permission notice shall be included in all\n"
    "copies or substantial portions of the Software.\n"
    "\n"
    "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n"
    "IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\n"
    "FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\n"
    "AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\n"
    "LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\n"
    "OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\n"
    "SOFTWARE.\n";

// The worker host frames JSON with a little-endian byte count.
int send_frame(const char *json) {
    uint32_t len = (uint32_t)strlen(json);
    uint8_t header[] = {len, len >> 8, len >> 16, len >> 24};
    return fwrite(header, 1, 4, stdout) == 4 && fwrite(json, 1, len, stdout) == len
        && fflush(stdout) == 0;
}

static cJSON *read_frame(void) {
    uint8_t header[4];

    if (fread(header, 1, 4, stdin) != 4) return NULL;
    size_t len = header[0] + 256u * header[1] + 65536u * header[2];
    if (header[3] || len > 128 * 1024) return NULL;
    char *frame = malloc(len + 1);
    if (!frame) return NULL;
    frame[len] = 0;
    cJSON *parsed = fread(frame, 1, len, stdin) == len ? cJSON_Parse(frame) : NULL;
    free(frame);
    return parsed;
}

enum { MAX_MARKERS = 65536, SPAWN = 1 << 26 };

static size_t markers_for(AxolotlSeedMapFeature *out, uint64_t seed, int version, int flags,
                          int dim, int x, int z, int w, int h, int scale, int mask) {
    if (!mask || scale > 64) return 0;
    int left = x * scale, top = z * scale;
    int right = left + w * scale - 1, bottom = top + h * scale - 1;
    size_t n = 0;
    if ((mask & SPAWN) && dim == 0 && !axolotl_seed_map_get_spawn(seed, version, flags, &out->x, &out->z)
        && out->x >= left && out->x <= right && out->z >= top && out->z <= bottom) {
        out->kind = SPAWN;
        out->end_ship = -1;
        n++;
    }
    if (mask & ~SPAWN) n += axolotl_seed_map_find_features(seed, version, flags, dim, left, top,
        right, bottom, mask & ~SPAWN, out + n, MAX_MARKERS - n);
    return n;
}

static int send_tile(double id, const uint8_t *rgb, const uint8_t *biomes, size_t count,
                     const AxolotlSeedMapFeature *markers, size_t n) {
    static const char digits[] = "0123456789abcdef";
    char *frame = malloc(count * 8 + 128 + n * 56);
    if (!frame) return 0;
    char *next = frame + sprintf(frame, "{\"Event\":{\"id\":%.0f,\"reply\":{\"pixels\":\"", id);
    for (size_t i = 0; i < count; i++) {
        for (int channel = 0; channel < 4; channel++) {
            uint8_t byte = channel == 3 ? biomes[i] : rgb[i * 3 + channel];
            *next++ = digits[byte >> 4];
            *next++ = digits[byte & 15];
        }
    }
    next += sprintf(next, "\",\"markers\":[");
    for (size_t i = 0; i < n; i++) {
        next += sprintf(next, "%s[%d,%d,%u,%d]", i ? "," : "", markers[i].x, markers[i].z, markers[i].kind, markers[i].end_ship);
    }
    strcpy(next, "]}}}");
    int ok = send_frame(frame);
    free(frame);
    return ok;
}

int number(const cJSON *command, const char *name) {
    const cJSON *field = cJSON_GetObjectItem(command, name);
    return cJSON_IsNumber(field) ? field->valueint : INT32_MIN;
}

static int container_of(const cJSON *command) {
    const cJSON *field = cJSON_GetObjectItem(command, "container");
    return cJSON_IsNumber(field) ? field->valueint : -1;
}

static int details(double id, const cJSON *command, uint64_t seed, int version, int flags, int dim, int x, int z) {
    if (!version || dim < -1 || dim > 1 || x < -31000000 || x > 31000000 || z < -31000000 || z > 31000000) return 0;
    const char *layout = cJSON_GetStringValue(cJSON_GetObjectItem(command, "layout"));
    char *json = layout ? axolotl_seed_map_ancient_city_layout(seed, version, x, z, layout, strlen(layout))
        : axolotl_seed_map_structure_details(seed, version, flags, dim, x, z, number(command, "feature"), container_of(command));
    if (!json) return 0;
    size_t size = strlen(json) + 128;
    char *frame = malloc(size);
    if (frame) snprintf(frame, size, "{\"Event\":{\"id\":%.0f,\"reply\":{\"details\":%s}}}", id, json);
    int sent = frame && send_frame(frame);
    free(frame);
    cJSON_free(json);
    return sent;
}

static int render(double id, const cJSON *command) {
    const char *seed = cJSON_GetStringValue(cJSON_GetObjectItem(command, "seed"));
    if (!seed) return 0;
    int version = axolotl_seed_map_java_version(number(command,"version"));
    int dim = number(command,"dimension"), scale = number(command,"scale");
    int x = number(command,"x"), z = number(command,"z");
    int flags = number(command, "flags") == 1 ? 1 : 0;
    const char *op = cJSON_GetStringValue(cJSON_GetObjectItem(command, "op"));
    if (op) return axl_dispatch(id, op, command, strtoull(seed, NULL, 10), version, flags, dim);
    if (cJSON_IsTrue(cJSON_GetObjectItem(command, "details")))
        return details(id, command, strtoull(seed, NULL, 10), version, flags, dim, x, z);
    int w = number(command,"width"), h = number(command,"height"), y = number(command,"elevation");
    int terrain = cJSON_IsTrue(cJSON_GetObjectItem(command,"terrain"));
    int contours = cJSON_IsTrue(cJSON_GetObjectItem(command,"contours"));
    if (!version || dim < -1 || dim > 1 || w < 1 || h < 1 || w > 512 || h > 512
        || y < -64 || y > 319 || (scale != 1 && scale != 4 && scale != 16 && scale != 64 && scale != 256)) return 0;
    if (x < -31000000 / scale || x > 31000000 / scale || z < -31000000 / scale || z > 31000000 / scale) return 0;
    int markers_only = cJSON_IsTrue(cJSON_GetObjectItem(command, "markers_only"));
    size_t count = markers_only ? 0 : (size_t)w * h;
    uint8_t *rgb = malloc(count ? count * 4 : 1);
    if (!rgb) return 0;
    uint8_t *biomes = rgb + count * 3;
    int status = markers_only ? 0 : axolotl_seed_map_render(strtoull(seed, NULL, 10), version, flags, dim,
        x, z, scale, w, h, y, terrain, contours, biomes, rgb, count * 3);
    const cJSON *mask = cJSON_GetObjectItem(command, "feature");
    AxolotlSeedMapFeature *markers = calloc(cJSON_IsNumber(mask) && mask->valueint ? MAX_MARKERS : 1, sizeof(*markers));
    if (!markers) { free(rgb); return 0; }
    size_t n = markers_for(markers, strtoull(seed, NULL, 10), version, flags, dim,
        x, z, w, h, scale, cJSON_IsNumber(mask) ? mask->valueint : 0);
    int sent = status == 0 && send_tile(id, rgb, biomes, count, markers, n);
    free(markers);
    free(rgb);
    return sent;
}

static int handle(const cJSON *request) {
    const cJSON *id = cJSON_GetObjectItem(request, "id");
    if (!cJSON_IsNumber(id)) return 0;
    int ok = render(id->valuedouble, cJSON_GetObjectItem(request, "command"));
    char frame[160];
    snprintf(frame, sizeof(frame), "{\"Finished\":{\"id\":%.0f,\"result\":%s}}", id->valuedouble,
        ok ? "{\"Ok\":null}" : "{\"Err\":\"Cubiomes tile generation failed\"}");
    return send_frame(frame);
}

int axlauncher_seed_map_v1(void) {
#ifdef _WIN32
    if (_setmode(_fileno(stdin), _O_BINARY) == -1 || _setmode(_fileno(stdout), _O_BINARY) == -1) return 1;
#endif
    if (!send_frame("\"Ready\"")) return 1;
    for (;;) {
        cJSON *frame = read_frame();
        if (!frame) return 1;
        int shutdown = cJSON_IsString(frame) && !strcmp(frame->valuestring, "Shutdown");
        int ok = shutdown || cJSON_HasObjectItem(frame, "Cancel") || handle(cJSON_GetObjectItem(frame, "Request"));
        cJSON_Delete(frame);
        if (shutdown || !ok) return ok ? 0 : 1;
    }
}
