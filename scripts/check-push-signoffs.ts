// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const {
  PRE_COMMIT_REMOTE_NAME: remote = "origin",
  PRE_COMMIT_REMOTE_BRANCH: branch,
  PRE_COMMIT_FROM_REF: previous,
  PRE_COMMIT_TO_REF: head = "HEAD",
} = process.env;

// Feature branches use the PR base. A direct push to main checks its own range.
const base = branch === "refs/heads/main" && previous ? previous : `refs/remotes/${remote}/main`;
const checker = fileURLToPath(new URL("./check-commit-message.ts", import.meta.url));
const result = spawnSync(process.execPath, [checker, "--range", base, head], { stdio: "inherit" });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
