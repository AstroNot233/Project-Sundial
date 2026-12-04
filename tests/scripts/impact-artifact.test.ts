// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";
import { renderImpactArtifact } from "../../scripts/impact-artifact.ts";
import { REPORT_MARKER } from "../../scripts/impact-report.ts";

const SHA_LENGTH = 40;
const expected = { repository: "owner/repo", pullRequest: 42, headSha: "a".repeat(SHA_LENGTH) };
const artifact = {
  context: { ...expected, baseSha: "b".repeat(SHA_LENGTH), analyzer: "@untrusted" },
  changedFiles: ["scripts/`name`\n@untrusted.ts"],
  affectedTests: ["tests/scripts/sample.test.ts"],
  affectedLookupOmitted: 0,
  cycles: [],
  index: { fileCount: 2, nodeCount: 7, languages: ["typescript"], filesWithParseErrors: 0 },
  note: "Untrusted comment body",
};

void test("renders analysis data with the publisher's Markdown and escapes paths", () => {
  const report = renderImpactArtifact(artifact, expected);
  assert.ok(report.startsWith(REPORT_MARKER));
  assert.ok(report.includes("``scripts/`name`\\n@untrusted.ts``"));
  assert.ok(report.includes("tests/scripts/sample.test.ts"));
  assert.ok(report.includes("with codegraph@"));
  assert.ok(!report.includes("with @untrusted"));
  assert.ok(!report.includes(artifact.note));
});

void test("rejects analysis routed to another PR, commit or repository", () => {
  for (const other of [
    { ...expected, pullRequest: 43 },
    { ...expected, headSha: "c".repeat(SHA_LENGTH) },
    { ...expected, repository: "fork/repo" },
  ]) {
    assert.throws(() => renderImpactArtifact(artifact, other), /does not match/);
  }
});

void test("rejects malformed graph data and markup in language identifiers", () => {
  for (const malformed of [
    { ...artifact, cycles: ["not a cycle"] },
    { ...artifact, affectedLookupOmitted: 2 },
    { ...artifact, index: { ...artifact.index, languages: ["https://example.com"] } },
  ]) {
    assert.throws(() => renderImpactArtifact(malformed, expected), /invalid/);
  }
});
