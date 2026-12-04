// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ENTRY = fileURLToPath(new URL("../../scripts/tech-debt-github.ts", import.meta.url));
const SHA_LENGTH = 40;
const HEAD = "a".repeat(SHA_LENGTH);
const MERGE = "b".repeat(SHA_LENGTH);
const DISCOVERY_SOURCE = `
  globalThis.fetch = async (url) => {
    if (!url.includes('/pulls?state=open&base=main')) throw new Error('Unexpected GitHub request');
    return Response.json([
      {number: 92, head: {sha: '${HEAD}', ref: 'topic', repo: {id: 123}}},
      {number: 93, head: {sha: '${MERGE}', ref: 'topic', repo: {id: 456}}},
    ]);
  };
`;

function run(command: "discover" | "refresh" | "verify", source: string, env: NodeJS.ProcessEnv): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, ["--import", `data:text/javascript,${encodeURIComponent(source)}`,
    ENTRY, command], {
    encoding: "utf8",
    env: { ...process.env, GITHUB_REPOSITORY: "example/project", GH_TOKEN: "fixture", ...env },
  });
}

function refresh(
  mode: "lookup-fails" | "merge-pending" | "merge-null-sha" | "conflict" | "conflict-already-published" | "conflict-race",
): SpawnSyncReturns<string> {
  const source = `
    let reads = 0;
    globalThis.fetch = async (url, options) => {
      if (url.endsWith('/pulls/92')) {
        reads += 1;
        const mode = ${JSON.stringify(mode)};
        if (mode === 'lookup-fails') return new Response(null, {status: 403});
        if (mode === 'merge-null-sha') {
          return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable: true, merge_commit_sha: null});
        }
        if (mode === 'conflict' || mode === 'conflict-already-published') {
          return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable: false, merge_commit_sha: null});
        }
        if (mode === 'conflict-race') {
          const mergeable = reads === 1 ? false : null;
          return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable, merge_commit_sha: null});
        }
        return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable: null});
      }
      if (url.endsWith('/commits/${HEAD}/status')) {
        const prior = ${JSON.stringify(mode)} === 'conflict-already-published'
          ? {context: 'Weekly debt quota', state: 'failure', description: 'Pull request conflicts with main'}
          : {context: 'Weekly debt quota', state: 'success'};
        return Response.json({statuses: [prior]});
      }
      if (url.endsWith('/statuses/${HEAD}') && options.method === 'POST') {
        process.stdout.write(options.body);
        return new Response(null, {status: 201});
      }
      throw new Error('Unexpected GitHub request');
    };
  `;
  // Execute the same CLI entry point used by the workflow, with a mock API.
  return run("refresh", source, { DEBT_PR_NUMBER: "92", DEBT_HEAD_SHA: HEAD });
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
  const unmaterialized = refresh("merge-null-sha");
  assert.equal(unmaterialized.status, 0, unmaterialized.stderr);
  assert.match(unmaterialized.stdout, /"state":"pending"/);
});

void test("a conflicting pull request publishes failure without failing refresh", () => {
  const result = refresh("conflict");
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /"state":"failure","description":"Pull request conflicts with main"/);
  assert.match(result.stderr, /PR #92 conflicts with main/);

  const deduplicated = refresh("conflict-already-published");
  assert.equal(deduplicated.status, 0, deduplicated.stderr);
  assert.equal(deduplicated.stdout, "");

  const raced = refresh("conflict-race");
  assert.equal(raced.status, 0, raced.stderr);
  assert.match(raced.stdout, /"state":"pending"/);
});

void test("verify still rejects a conflicting pull request when ruleset delegation is inactive", () => {
  const source = `
    globalThis.fetch = async (url) => {
      if (url.includes('/rules/branches/main?')) return Response.json([]);
      if (url.endsWith('/pulls/92')) {
        return Response.json({number: 92, state: 'open', base: {ref: 'main'}, head: {sha: '${HEAD}'}, mergeable: false, merge_commit_sha: null});
      }
      throw new Error('Unexpected GitHub request');
    };
  `;
  const result = run("verify", source, { DEBT_PR_NUMBER: "92", DEBT_HEAD_SHA: HEAD });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Pull request #92 conflicts with main/);
});

void test("aggregate CI delegates approval checks only when the live status is required", () => {
  const source = (context: string): string => `
    globalThis.fetch = async (url) => {
      if (url.includes('/rules/branches/main?')) return Response.json([{
        type: 'required_status_checks', parameters: {required_status_checks: [{context: ${JSON.stringify(context)}, integration_id: 15368}]},
      }]);
      if (url.endsWith('/pulls/92')) return new Response(null, {status: 403});
      throw new Error('Unexpected GitHub request');
    };
  `;
  const env = { DEBT_PR_NUMBER: "92", DEBT_HEAD_SHA: HEAD };
  const active = run("verify", source("Weekly debt quota"), env);
  assert.equal(active.status, 0, active.stderr);
  assert.match(active.stdout, /ruleset requires the live weekly debt status/);
  const bootstrap = run("verify", source("CI result"), env);
  assert.equal(bootstrap.status, 1);
  assert.match(bootstrap.stderr, /GitHub returned 403 for \/pulls\/92/);
});

void test("discovery uses the PR head and scopes fork signals to the source repository", () => {
  const root = mkdtempSync(join(tmpdir(), "debt-discovery-"));
  try {
    const signal = { GITHUB_EVENT_NAME: "workflow_run", DEBT_SIGNAL_REPO: "123", DEBT_SIGNAL_BRANCH: "topic" };
    const expected = `targets=[{"number":92,"head":"${HEAD}"}]\n`;
    const direct = join(root, "direct.txt");
    const result = run("discover", "globalThis.fetch = () => { throw new Error('unexpected lookup'); };", {
      ...signal, DEBT_PR_NUMBER: "92", DEBT_SIGNAL_PR_HEAD: HEAD, GITHUB_OUTPUT: direct,
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(direct, "utf8"), expected);
    const fork = join(root, "fork.txt");
    const scoped = run("discover", DISCOVERY_SOURCE, {
      ...signal, DEBT_PR_NUMBER: "", DEBT_SIGNAL_PR_HEAD: "", GITHUB_OUTPUT: fork,
    });
    assert.equal(scoped.status, 0, scoped.stderr);
    assert.equal(readFileSync(fork, "utf8"), expected);
  } finally {
    rmSync(root, { recursive: true });
  }
});
