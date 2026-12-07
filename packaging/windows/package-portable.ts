// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";

const NODE_ARGUMENT_OFFSET = 2;

function packagePortable(executable: string, outputDirectory: string): void {
  const source = resolve(executable);
  const output = resolve(outputDirectory);
  const staging = mkdtempSync(join(tmpdir(), "axlauncher-portable-"));
  const archive = join(output, "axlauncher-portable-windows-x64.zip");
  try {
    mkdirSync(output, { recursive: true });
    copyFileSync(source, join(staging, basename(source)));
    mkdirSync(join(staging, ".axolotl"));
    writeFileSync(join(staging, ".axolotl", ".keep"), "");
    const result = spawnSync("tar.exe", ["-a", "-cf", archive, "-C", staging, basename(source), ".axolotl"], {
      stdio: "inherit",
      windowsHide: true,
    });
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error("tar could not create the portable archive.");
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}

const [executable, outputDirectory] = process.argv.slice(NODE_ARGUMENT_OFFSET);
if (!executable || !outputDirectory) {
  throw new Error("Usage: node packaging/windows/package-portable.ts <axlauncher.exe> <output-directory>");
}
packagePortable(executable, outputDirectory);
