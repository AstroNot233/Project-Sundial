// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const CHECKER = fileURLToPath(new URL("./check-commit-message.ts", import.meta.url));
export const SIGN_OFF = "Signed-off-by: Contributor <contributor@example.com>";

export function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

export function withRepository(run: (cwd: string) => void): void {
  const cwd = mkdtempSync(join(tmpdir(), "trailer-check-"));
  try {
    git(cwd, "init", "--quiet", "--initial-branch=main", "--template=");
    git(cwd, "config", "core.hooksPath", ".git/hooks");
    git(cwd, "config", "commit.gpgsign", "false");
    git(cwd, "config", "user.name", "Contributor");
    git(cwd, "config", "user.email", "contributor@example.com");
    git(cwd, "commit", "--quiet", "--allow-empty", "-sm", "chore: start the repository");
    git(cwd, "update-ref", "refs/remotes/origin/main", git(cwd, "rev-parse", "main"));
    git(cwd, "switch", "--quiet", "-c", "change");
    run(cwd);
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}

export function commit(cwd: string, subject: string, ...options: string[]): string {
  git(cwd, "commit", "--quiet", "--allow-empty", "-m", subject, ...options);
  return git(cwd, "rev-parse", "--short", "HEAD");
}

export function commitMessage(cwd: string, message: string): string {
  const path = join(cwd, "COMMIT_MSG");
  writeFileSync(path, message);
  git(cwd, "commit", "--quiet", "--allow-empty", "-F", path);
  return git(cwd, "rev-parse", "--short", "HEAD");
}
