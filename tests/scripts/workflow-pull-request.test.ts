// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";
import { matchingPullRequest } from "../../scripts/workflow-pull-request.ts";

const SHA_LENGTH = 40;
const head = { ref: "topic", sha: "a".repeat(SHA_LENGTH), repo: { id: 123 } };
const pullRequest = { number: 42, head };
const run = { head_branch: head.ref, head_sha: head.sha, head_repository: { id: 123, owner: { login: "fork" } }, pull_requests: [] };

void test("finds an open fork PR when the run omits its PR association", () => {
  assert.equal(matchingPullRequest(run, [
    { number: 41, head: { ...head, repo: { id: 321 } } },
    pullRequest,
  ]), pullRequest);
});

void test("skips a stale run, a deleted fork, or a branch mismatch", () => {
  for (const current of [
    { ...head, sha: "b".repeat(SHA_LENGTH) },
    { ...head, repo: null },
    { ...head, ref: "other" },
  ]) {
    assert.equal(matchingPullRequest(run, [{ ...pullRequest, head: current }]), undefined);
  }
});

void test("requires a corroborated association when multiple PRs share the head", () => {
  const other = { ...pullRequest, number: 43 };
  assert.equal(matchingPullRequest(run, [pullRequest, other]), undefined);
  assert.equal(matchingPullRequest({ ...run, pull_requests: [other] }, [pullRequest, other]), other);
  assert.equal(matchingPullRequest({ ...run, pull_requests: [other] }, [pullRequest]), undefined);
});
