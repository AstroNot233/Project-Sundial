// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";
import { REPORT_MARKER } from "../../scripts/impact-report.ts";
import { impactComment, publish } from "../../scripts/post-impact-comment.ts";

const target = { repository: "owner/repo", pullRequest: 104, headSha: "head", baseSha: "base" };
const runUrl = "https://github.com/owner/repo/actions/runs/1";
const OVERSIZED_REPORT_LENGTH = 65_000;

void test("links to the full artifact when a report exceeds the comment limit", () => {
  const report = `${REPORT_MARKER}\n${"a".repeat(OVERSIZED_REPORT_LENGTH)}`;
  const body = impactComment(report, runUrl, target.headSha);
  assert.ok(body.startsWith(REPORT_MARKER));
  assert.ok(body.includes(`${runUrl}#artifacts`));
  assert.ok(!body.includes(report));
});

void test("replaces a stale report if the pull request moves during the write", () => {
  const writes: string[][] = [];
  const revisions = ["head base", "new-head base"];
  publish((args, input) => {
    if (input !== undefined) {
      writes.push([...args, input]);
      return "123";
    }
    return args.includes("--paginate") ? "" : revisions.shift() ?? "";
  }, target, "old report");
  assert.deepEqual(writes.map((args) => args[2]), ["POST", "PATCH"]);
  assert.ok(writes[1]?.includes("repos/owner/repo/issues/comments/123"));
  assert.ok(writes[1]?.some((argument) => argument.includes("changed while this report was being published")));
});

void test("skips publication when the base or head was already changed", () => {
  for (const revision of ["new-head base", "head new-base", ""]) {
    publish((args, input) => {
      assert.equal(input, undefined);
      return args.includes("--paginate") ? "123" : revision;
    }, target, "old report");
  }
});
