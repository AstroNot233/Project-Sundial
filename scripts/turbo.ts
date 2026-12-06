// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const PLATFORM_PACKAGES: Partial<Record<NodeJS.Platform, string>> = {
  win32: "@axlauncher/platform-windows",
  linux: "@axlauncher/platform-linux",
  darwin: "@axlauncher/platform-macos",
};

/// `node <script>` puts the interpreter and the script path ahead of the
/// arguments meant for this program.
const NODE_ARGUMENT_OFFSET = 2;

function main(argv: readonly string[]): number {
  const [task, ...rest] = argv;
  if (task === undefined) {
    console.error("usage: node scripts/turbo.ts <task> [...turbo args]");
    return 1;
  }

  const platformPackage = PLATFORM_PACKAGES[process.platform];
  if (!platformPackage) {
    console.error(`Unsupported desktop host: ${process.platform}`);
    return 1;
  }

  const filter = task === "build" || task === "dev" ? platformPackage : "//";
  const turbo = fileURLToPath(import.meta.resolve("turbo/bin/turbo"));
  const result = spawnSync(process.execPath, [turbo, "run", task, `--filter=${filter}`, ...rest], {
    stdio: "inherit",
  });

  return result.status ?? 1;
}

process.exit(main(process.argv.slice(NODE_ARGUMENT_OFFSET)));
