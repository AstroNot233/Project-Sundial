// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Prints the GitHub Actions cache key for an architecture's AppImage runtime.
//
// Usage: node packaging/linux/runtime-cache-key.ts <architecture>

import { parseArchitecture, runtimeCacheKey } from "./appimage-runtime.ts";
import { argument } from "./package.ts";

const architecture = parseArchitecture(argument(process.argv[2], "architecture"));
console.log(runtimeCacheKey(architecture));
