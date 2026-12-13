// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#ifndef AXOLOTL_SEED_MAP_OPS_H
#define AXOLOTL_SEED_MAP_OPS_H

#include "loot/cjson/cJSON.h"
#include <stdint.h>

int send_frame(const char *json);
int number(const cJSON *command, const char *name);

/* Answers one named request with an {"Event":{"reply":{"result":...}}} frame. */
int axl_dispatch(double id, const char *op, const cJSON *command, uint64_t seed, int mc, int flags,
    int dimension);

#endif
