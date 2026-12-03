// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ENTRY = fileURLToPath(new URL("../../scripts/tech-debt-github.ts", import.meta.url));
const SHA_LENGTH = 40;
const HEAD = "a".repeat(SHA_LENGTH);

function refresh(mode: "lookup-fails" | "merge-pending"): SpawnSyncReturns<string> {
  const source = `
    globalThis.fetch = async (url, options) => {
      if (url.endsWith('/pulls/92')) {
        if (${JSON.stringify(mode)} === 'lookup-fails') return new Response(null, {status: 403});
        return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable: null});
      }
      if (url.endsWith('/commits/${HEAD}/status')) {
        return Response.json({statuses: [{context: 'Weekly debt quota', state: 'success'}]});
      }
      if (url.endsWith('/statuses/${HEAD}') && options.method === 'POST') {
        process.stdout.write(options.body);
        return new Response(null, {status: 201});
      }
      throw new Error('Unexpected GitHub request');
    };
  `;
  // Execute the same CLI entry point used by the workflow, with a mock API.
  return spawnSync(process.execPath, ["--import", `data:text/javascript,${encodeURIComponent(source)}`,
    ENTRY, "refresh"], {
    encoding: "utf8",
    env: { ...process.env, GITHUB_REPOSITORY: "example/project", GH_TOKEN: "fixture", DEBT_PR_NUMBER: "92", DEBT_HEAD_SHA: HEAD },
  });
}

void test("a failed initial PR lookup replaces any previous successful status", () => {
  const result = refresh("lookup-fails");
  assert.equal(result.status, 1);
  assert.match(result.stdout, /"state":"error"/);
  assert.match(result.stderr, /GitHub returned 403/);
});

void test("an unresolved merge tree publishes pending", () => {
  const result = refresh("merge-pending");
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /"state":"pending"/);
});
