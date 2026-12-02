// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Temporary repositories used by the ratchet tests.
//
// The ratchet reads only tracked files, so every fixture is a real Git
// repository. Tests can then add, modify or remove files exactly as a
// contributor would before running the checker.

import { execFileSync, spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  COUNTER_VERSION,
  COVERAGE_METRICS,
  METRIC_DEFINITIONS,
} from "./ratchet-metrics.ts";

const RATCHET = fileURLToPath(new URL("./ratchet.ts", import.meta.url));
const FIXTURE_PREFIX = "ratchet-";
const SUMMARY_ENV = "GITHUB_STEP_SUMMARY";
const BASELINE_PATH = "tests/ci-ratchet.toml";
const COPYRIGHT_HEADER = "# SPDX" + "-FileCopyrightText: 2026 Axolotl Team";
const LICENSE_HEADER = "# SPDX" + "-License-Identifier: GPL-3.0-only";
const COMMIT_IDENTITY = [
  "-c",
  "user.name=Ratchet Fixture",
  "-c",
  "user.email=ratchet@example.invalid",
  "-c",
  "commit.gpgsign=false",
] as const;

function git(root: string, ...args: readonly string[]): string {
  return execFileSync("git", [...COMMIT_IDENTITY, ...args], {
    cwd: root,
    encoding: "utf8",
  }).trim();
}

export function writeFixture(
  root: string,
  relative: string,
  content: string,
): void {
  const path = join(root, relative);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

/// Create a committed fixture repository from `files`.
export function createRepository(
  files: Readonly<Record<string, string>>,
): string {
  const root = mkdtempSync(join(tmpdir(), FIXTURE_PREFIX));
  git(root, "init", "--quiet", "--initial-branch=main", "--template=");
  for (const [relative, content] of Object.entries(files)) {
    writeFixture(root, relative, content);
  }
  git(root, "add", "--all");
  git(root, "commit", "--quiet", "-m", "chore: create ratchet fixture");
  return root;
}

export function removeRepository(root: string): void {
  rmSync(root, { recursive: true, force: true });
}

/// A complete baseline with all keys at zero except the required metadata.
export function baselineTemplate(): string {
  const lines = [
    COPYRIGHT_HEADER,
    LICENSE_HEADER,
    "#",
    "# Fixture ratchet baseline.",
    "# Keep this comment: update must preserve comments and key order.",
    "schema_version = 1",
    `counter_version = ${String(COUNTER_VERSION)}`,
    'measured_at = "0000000000000000000000000000000000000000"',
    "",
    "# --- ceiling: must stay <= baseline ---",
  ];
  for (const definition of METRIC_DEFINITIONS) {
    if (definition.direction === "ceiling") {
      lines.push(`${definition.name} = 0`);
    }
  }
  lines.push("", "# --- floor: must stay >= baseline ---");
  for (const definition of METRIC_DEFINITIONS) {
    if (definition.direction === "floor") {
      lines.push(`${definition.name} = 0`);
    }
  }
  lines.push("", "# --- coverage: disabled until the first measured run ---");
  lines.push("coverage_measured = false");
  for (const metric of COVERAGE_METRICS) {
    lines.push(`${metric} = 0`);
  }
  return `${lines.join("\n")}\n`;
}

/// The smallest file set that every metric can scan.
export function baseFiles(): Record<string, string> {
  return {
    "Cargo.toml": "[workspace]\n",
    "Cargo.lock": "",
    "deny.toml": "",
    ".deslop-please.allow": "",
    "README.md": "# Fixture\n",
    "apps/example/src/lib.rs": "pub fn example() {}\n",
    [BASELINE_PATH]: baselineTemplate(),
  };
}

function childEnvironment(
  summary: string | undefined,
): NodeJS.ProcessEnv {
  const environment = { ...process.env };
  environment[SUMMARY_ENV] = undefined;
  if (summary !== undefined) {
    environment[SUMMARY_ENV] = summary;
  }
  return environment;
}

/// Run the ratchet CLI in `root`.
export function runRatchet(
  root: string,
  args: readonly string[],
  summary?: string,
): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, [RATCHET, ...args], {
    cwd: root,
    encoding: "utf8",
    env: childEnvironment(summary),
  });
}

/// Create a repository and tighten the baseline to its actual values.
export function updatedRepository(
  files: Readonly<Record<string, string>> = {},
): string {
  const root = createRepository({ ...baseFiles(), ...files });
  const result = runRatchet(root, ["update", "--allow-debt"]);
  if (result.status !== 0) {
    throw new Error(`ratchet update failed: ${result.stderr}`);
  }
  return root;
}

export function readFixture(root: string, relative: string): string {
  return readFileSync(join(root, relative), "utf8");
}
