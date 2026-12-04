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
const BASE = "c".repeat(SHA_LENGTH);
const MOVED = "d".repeat(SHA_LENGTH);
const PR_URL = "https://github.com/example/project/pull/92";
const DISCOVERY_SOURCE = `
  globalThis.fetch = async (url) => {
    if (!url.includes('/pulls?state=open&per_page=')) throw new Error('Unexpected GitHub request');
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

type RefreshMode =
  | "lookup-fails" | "confirmed-fallback" | "missing-mergeability" | "merge-pending" | "merge-null-sha"
  | "conflict" | "deduped" | "mergeability-race" | "base-race" | "main-race" | "head-race"
  | "retargeted" | "legacy-status" | "ambiguous-legacy"
  | "unrelated-context" | "unrelated-pr" | "shared-head" | "main-head" | "target-race"
  | "invalid-ledger-change" | "invalid-ledger-syntax" | "git-error" | "network-error" | "post-error";

const GIT_MOCK = `
    import childProcess from 'node:child_process';
    import timers from 'node:timers/promises';
    import { syncBuiltinESMExports } from 'node:module';
    timers.setTimeout = async () => {};
    childProcess.execFileSync = (command, [operation, ...args]) => {
      if (command !== 'git') throw new Error('Unexpected command: ' + command);
      if (operation === 'fetch') return '';
      if (operation === 'rev-parse') {
        const commit = {'HEAD': '${BASE}', 'FETCH_HEAD': '${MERGE}', '${MERGE}^1': '${BASE}',
          '${MERGE}^2': '${HEAD}', '--is-shallow-repository': 'false'}[args[0]];
        if (commit) return commit;
      }
      if (operation === 'ls-tree') {
        return '100644 blob ' + args.at(-1) + '\\tdocs/tech-debt-ledger.toml\\0';
      }
      if (operation === 'cat-file') {
        if (mode === 'git-error') throw new Error('Git object read failed');
        const evaluatingCandidate = args.at(-1) === '${MERGE}';
        if (evaluatingCandidate && mode === 'invalid-ledger-syntax') return Buffer.from('[');
        const start = evaluatingCandidate && mode === 'invalid-ledger-change' ? '2099-W02' : '2099-W01';
        return Buffer.from('schema_version = 1\\nenforcement_start_week = "' + start + '"\\n');
      }
      throw new Error('Unexpected git operation: ' + operation);
    };
    syncBuiltinESMExports();
`;

const STATUS_MOCK = `
      if (url.endsWith('/commits/${HEAD}/status')) {
        if (mode === 'unrelated-context') return Response.json({statuses: [{...conflict, context: 'Other job'}]});
        if (mode === 'unrelated-pr') {
          return Response.json({statuses: [{...conflict, target_url: '${PR_URL.replace(/92$/, "93")}'}]});
        }
        if (mode === 'legacy-status' || mode === 'ambiguous-legacy') {
          return Response.json({statuses: [{...conflict, target_url: null}]});
        }
        const statuses = retarget || mode === 'deduped' || mode === 'base-race' ? [conflict] : [];
        return Response.json({statuses});
      }
      if (url.endsWith('/statuses/${HEAD}') && options.method === 'POST') {
        postAttempts += 1;
        if (mode === 'post-error' && postAttempts === 1) return new Response(null, {status: 503});
        process.stdout.write('STATUS ' + options.body + '\\n');
        return new Response(null, {status: 201});
      }
`;

function refresh(mode: RefreshMode): SpawnSyncReturns<string> {
  const source = `
    const mode = ${JSON.stringify(mode)};
    ${GIT_MOCK}
    let reads = 0;
    let postAttempts = 0;
    const retarget = ['retargeted', 'legacy-status', 'ambiguous-legacy', 'unrelated-context', 'unrelated-pr', 'shared-head',
      'main-head', 'target-race'].includes(mode);
    const clean = ['invalid-ledger-change', 'invalid-ledger-syntax', 'git-error', 'network-error', 'post-error'].includes(mode);
    const conflict = {context: 'Weekly debt quota', state: 'failure', description: 'Pull request conflicts with main',
      target_url: '${PR_URL}'};
    globalThis.fetch = async (url, options) => {
      if (url.endsWith('/pulls/92')) {
        reads += 1;
        if (mode === 'lookup-fails' || mode === 'confirmed-fallback') return new Response(null, {status: 403});
        let mergeable = clean || mode === 'merge-null-sha';
        if (mode === 'merge-pending' || (mode === 'mergeability-race' && reads > 1)) mergeable = null;
        if (mode === 'missing-mergeability') mergeable = undefined;
        const base = {
          ref: retarget && (mode !== 'target-race' || reads === 1) ? 'release' : 'main',
          sha: mode === 'base-race' && reads > 1 ? '${MOVED}' : '${BASE}',
        };
        const head = {sha: mode === 'head-race' && reads > 1 ? '${MOVED}' : '${HEAD}'};
        return Response.json({number: 92, state: 'open', base, head, mergeable,
          merge_commit_sha: clean ? '${MERGE}' : null, user: {login: 'author'}, labels: [], created_at: '2026-12-01'});
      }
      if (url.includes('/pulls/92/reviews?')) {
        if (mode === 'network-error' && reads > 1) throw new Error('Review request disconnected');
        return Response.json([]);
      }
      if (url.includes('/pulls?state=open&')) {
        if (mode === 'confirmed-fallback') {
          return Response.json([{number: 92, state: 'open', head: {sha: '${HEAD}'}, base: {ref: 'main', sha: '${BASE}'}}]);
        }
        return Response.json(mode === 'shared-head' ? [
          {number: 92, head: {sha: '${HEAD}'}}, {number: 93, head: {sha: '${HEAD}'}},
        ] : mode === 'confirmed-fallback'
          ? [{number: 92, state: 'open', head: {sha: '${HEAD}'}, base: {ref: 'main', sha: '${BASE}'}}] : []);
      }
      if (url.endsWith('/git/ref/heads/main')) {
        const tip = mode === 'main-race' ? '${MOVED}' : mode === 'main-head' ? '${HEAD}' : '${BASE}';
        return Response.json({object: {sha: tip}});
      }
      if (url.includes('/commits/${HEAD}/pulls?')) {
        return Response.json(mode === 'ambiguous-legacy' ? [{number: 92}, {number: 93}] : [{number: 92}]);
      }
      ${STATUS_MOCK}
      throw new Error('Unexpected GitHub request: ' + url);
    };
  `;
  return run("refresh", source, { DEBT_PR_NUMBER: "92", DEBT_HEAD_SHA: HEAD });
}

function published(result: SpawnSyncReturns<string>): unknown[] {
  return result.stdout.split("\n").filter((line) => line.startsWith("STATUS "))
    .map((line) => JSON.parse(line.slice("STATUS ".length)) as unknown);
}

function status(state: string, description: string): Record<string, string> {
  return { context: "Weekly debt quota", state, description, target_url: PR_URL };
}

void test("a failed initial PR lookup only publishes error to a separately verified head", () => {
  const result = refresh("lookup-fails");
  assert.equal(result.status, 1);
  assert.deepEqual(published(result), []);
  assert.match(result.stderr, /GitHub returned 403/);
  const verified = refresh("confirmed-fallback");
  assert.equal(verified.status, 1);
  assert.deepEqual(published(verified), [status("error", "Weekly debt quota could not be verified")]);
  assert.match(verified.stderr, /GitHub returned 403/);
});

void test("unmaterialized merge data is pending but missing mergeability is an error", () => {
  for (const mode of ["merge-pending", "merge-null-sha"] as const) {
    const result = refresh(mode);
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(published(result), [status("pending", "Waiting for current GitHub pull request state")]);
  }
  const malformed = refresh("missing-mergeability");
  assert.equal(malformed.status, 1);
  assert.deepEqual(published(malformed), [status("error", "Weekly debt quota could not be verified")]);
  assert.match(malformed.stderr, /GitHub did not return pull request mergeability/);
});

void test("a conflicting pull request publishes failure without failing refresh", () => {
  const result = refresh("conflict");
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(published(result), [status("failure", "Pull request conflicts with main")]);
  assert.match(result.stderr, /PR #92 conflicts with main/);

  const deduplicated = refresh("deduped");
  assert.equal(deduplicated.status, 0, deduplicated.stderr);
  assert.deepEqual(published(deduplicated), []);
});

void test("a changed head, base, main tip or mergeability invalidates a conflict even on a dedup hit", () => {
  for (const mode of ["mergeability-race"] as const) {
    const result = refresh(mode);
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(published(result), [status("pending", "Waiting for current GitHub pull request state")]);
  }
  for (const mode of ["base-race", "main-race", "head-race"] as const) {
    const stale = refresh(mode);
    assert.equal(stale.status, 0, stale.stderr);
    assert.deepEqual(published(stale), []);
  }
});

void test("retargeting clears a stale quota failure only on the same eligible head", () => {
  for (const mode of ["retargeted", "legacy-status"] as const) {
    const cleared = refresh(mode);
    assert.equal(cleared.status, 0, cleared.stderr);
    assert.deepEqual(published(cleared), [status("success", "Pull request does not target main")]);
  }
  for (const mode of ["unrelated-context", "unrelated-pr", "shared-head", "main-head", "target-race", "ambiguous-legacy"] as const) {
    const untouched = refresh(mode);
    assert.equal(untouched.status, 0, untouched.stderr);
    assert.deepEqual(published(untouched), []);
  }
});

void test("a confirmed ledger policy violation publishes failure without failing refresh", () => {
  const invalid = refresh("invalid-ledger-change");
  assert.equal(invalid.status, 0, invalid.stderr);
  assert.match(invalid.stderr, /enforcement start week is immutable/);
  assert.deepEqual(published(invalid), [status("failure", "Pull request debt validation failed")]);
});

void test("Git, parser, GitHub transport and status POST errors fail refresh even after reporting status", () => {
  for (const [mode, diagnostic] of [
    ["git-error", /Git object read failed/],
    ["invalid-ledger-syntax", /TomlError/],
    ["network-error", /Review request disconnected/],
    ["post-error", /GitHub refused the debt status with HTTP 503/],
  ] as const) {
    const result = refresh(mode);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, diagnostic);
    assert.deepEqual(published(result), [status("error", "Weekly debt quota could not be verified")]);
  }
});

void test("verify still rejects a conflicting pull request when ruleset delegation is inactive", () => {
  const source = `
    globalThis.fetch = async (url) => {
      if (url.includes('/rules/branches/main?')) return Response.json([]);
      if (url.endsWith('/pulls/92')) {
        return Response.json({number: 92, state: 'open', base: {ref: 'main', sha: '${BASE}'}, head: {sha: '${HEAD}'}, mergeable: false, merge_commit_sha: null});
      }
      if (url.endsWith('/git/ref/heads/main')) return Response.json({object: {sha: '${BASE}'}});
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
