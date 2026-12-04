// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Applies `module:`, `version:` and `status: unreviewed` labels to a pull
// request, based on the paths it changes.
//
// The changed files come from the GitHub API. The labeling workflow checks
// out only trusted scripts from the default branch.

import { execFileSync } from "node:child_process";

import { modulesForPaths } from "./pull-request-labels.ts";
import { ensureVersionLabel } from "./version-labels.ts";

/// The repository the workflow runs in, e.g. `owner/name`.
const REPOSITORY = process.env["GITHUB_REPOSITORY"];

const REVIEWED = "status: reviewed";
const UNREVIEWED = "status: unreviewed";

interface PullRequestState {
  readonly state: string;
  readonly base: { readonly sha: string };
  readonly labels: readonly { readonly name: string }[];
}

function changedPaths(number: string): string[] {
  const output = execFileSync(
    "gh",
    ["api", `repos/${REPOSITORY ?? ""}/pulls/${number}/files`, "--paginate", "--jq", ".[].filename"],
    { encoding: "utf8" },
  );
  return output.split("\n").filter((line) => line.length > 0);
}

function reviews(number: string): string[] {
  return execFileSync("gh", [
    "api", `repos/${REPOSITORY ?? ""}/pulls/${number}/reviews`, "--paginate", "--jq", ".[].state",
  ], { encoding: "utf8" }).split("\n");
}

/// Reads the version from the workspace package section of the base manifest.
export function workspaceVersion(manifest: string): string | undefined {
  const section = manifest.split(/^[ \t]*\[/m).find((table) => /^workspace\.package\]/.test(table));
  return /^\s*version\s*=\s*"([0-9][0-9A-Za-z.+-]*)"/m.exec(section ?? "")?.[1];
}

function baseManifest(base: string): string {
  return execFileSync("gh", [
    "api", "--method", "GET", `repos/${REPOSITORY ?? ""}/contents/Cargo.toml`, "-f", `ref=${base}`,
    "-H", "Accept: application/vnd.github.raw+json",
  ], {
    encoding: "utf8",
  });
}

function apply(number: string, add: readonly string[], remove: readonly string[]): void {
  execFileSync(
    "gh",
    ["pr", "edit", number, "--repo", REPOSITORY ?? "",
      ...add.flatMap((label) => ["--add-label", label]),
      ...remove.flatMap((label) => ["--remove-label", label])],
    { stdio: "inherit" },
  );
}

/// Reconciles the review state and the version of the current base branch.
export function labelChanges(
  labels: readonly string[], modules: readonly string[], states: readonly string[], version?: string,
): {
  add: string[]; remove: string[];
} {
  const current = new Set(labels);
  const reviewed = states.some((state) => state === "APPROVED" || state === "CHANGES_REQUESTED");
  const status = reviewed ? REVIEWED : UNREVIEWED;
  const obsoleteStatus = reviewed ? UNREVIEWED : REVIEWED;
  const desired = [...modules.map((module) => `module: ${module}`), status];
  if (version !== undefined) {
    desired.push(version);
  }
  return {
    add: desired.filter((label) => !current.has(label)),
    remove: labels.filter((label) => (version !== undefined && label.startsWith("version: ") && label !== version) ||
      label === obsoleteStatus),
  };
}

function main(): number {
  const number = process.env["PR_NUMBER"];
  if (!REPOSITORY || !number || !/^[1-9]\d*$/.test(number)) {
    console.error("GITHUB_REPOSITORY and a valid PR_NUMBER are required");
    return 1;
  }
  const pr = JSON.parse(execFileSync("gh", ["api", `repos/${REPOSITORY}/pulls/${number}`], {
    encoding: "utf8",
  })) as PullRequestState;
  if (pr.state !== "open") {
    return 0;
  }
  const modules = modulesForPaths(changedPaths(number));
  const version = workspaceVersion(baseManifest(pr.base.sha));
  const versionLabel = version === undefined ? undefined : `version: ${version}`;
  const { add, remove } = labelChanges(pr.labels.map(({ name }) => name), modules, reviews(number), versionLabel);
  if (versionLabel !== undefined && add.includes(versionLabel)) {
    ensureVersionLabel(versionLabel);
  }
  if (add.length > 0 || remove.length > 0) {
    apply(number, add, remove);
  }
  return 0;
}

if (import.meta.main) {
  process.exitCode = main();
}
