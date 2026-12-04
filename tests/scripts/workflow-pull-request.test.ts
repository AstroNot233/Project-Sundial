// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";
import { matchingPullRequests } from "../../scripts/workflow-pull-request.ts";

const SHA_LENGTH = 40;
const head = { ref: "topic", sha: "a".repeat(SHA_LENGTH), repo: { id: 123 } };
const pullRequest = { number: 42, head, base: { sha: "c".repeat(SHA_LENGTH) } };
const run = { head_branch: head.ref, head_sha: head.sha, head_repository: { id: 123, owner: { login: "fork" } }, pull_requests: [] };

void test("finds an open fork PR when the run omits its PR association", () => {
  assert.deepEqual(matchingPullRequests(run, [
    { ...pullRequest, number: 41, head: { ...head, repo: { id: 321 } } },
    pullRequest,
  ], "impact"), [pullRequest]);
});

void test("skips a stale run, a deleted fork, or a branch mismatch", () => {
  for (const current of [
    { ...head, sha: "b".repeat(SHA_LENGTH) },
    { ...head, repo: null },
    { ...head, ref: "other" },
  ]) {
    assert.deepEqual(matchingPullRequests(run, [{ ...pullRequest, head: current }], "impact"), []);
  }
});

void test("refreshes each matching PR when a fork omits the association", () => {
  const other = { ...pullRequest, number: 43 };
  assert.deepEqual(matchingPullRequests(run, [pullRequest, other], "impact"), [pullRequest, other]);
  assert.deepEqual(matchingPullRequests({ ...run, pull_requests: [other] }, [pullRequest, other], "impact"), [other]);
  assert.deepEqual(matchingPullRequests({ ...run, pull_requests: [other] }, [pullRequest], "impact"), []);
});

void test("corroborates a known PR across a branch rename", () => {
  const renamed = { ...pullRequest, head: { ...head, ref: "renamed" } };
  assert.deepEqual(matchingPullRequests({ ...run, pull_requests: [pullRequest] }, [renamed], "impact"), [renamed]);
});

void test("triage refreshes the live PR when a review signal points to an older commit", () => {
  const updated = { ...pullRequest, head: { ...head, sha: "b".repeat(SHA_LENGTH) } };
  assert.deepEqual(matchingPullRequests({ ...run, pull_requests: [pullRequest] }, [updated], "triage"), [updated]);
});
