// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { ANALYZER, TRAVERSAL_DEPTH, buildReport, type IndexSummary } from "./impact-analysis.ts";
import { renderComment } from "./impact-report.ts";

const COMMIT_SHA = /^[a-f0-9]{40}$/;
const LANGUAGE = /^[a-z][a-z0-9_+# -]{0,31}$/i;
const MAX_PATH_LENGTH = 4096;

interface PullRequestIdentity {
  readonly repository: string;
  readonly pullRequest: number;
  readonly headSha: string;
}

function object(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("The impact artifact contains an invalid object");
  }
  return Object.fromEntries(Object.entries(value));
}

function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw new Error("The impact artifact contains an invalid count");
  }
  return value;
}

function strings(value: unknown, valid: (item: string) => boolean): string[] {
  if (!Array.isArray(value) || !value.every((item: unknown): item is string =>
    typeof item === "string" && valid(item))) {
    throw new Error("The impact artifact contains an invalid text list");
  }
  return value;
}

function paths(value: unknown): string[] {
  return strings(value, (path) => path.length > 0 && path.length <= MAX_PATH_LENGTH && !path.includes("\0"));
}

function indexSummary(value: unknown): IndexSummary {
  const index = object(value);
  return {
    fileCount: count(index.fileCount),
    nodeCount: count(index.nodeCount),
    languages: strings(index.languages, (language) => LANGUAGE.test(language)),
    filesWithParseErrors: count(index.filesWithParseErrors),
  };
}

/// Renders data from a PR run using the trusted publisher's report format.
export function renderImpactArtifact(value: unknown, expected: PullRequestIdentity): string {
  const input = object(value);
  const context = object(input.context);
  if (context.repository !== expected.repository || context.pullRequest !== expected.pullRequest ||
    context.headSha !== expected.headSha || typeof context.baseSha !== "string" || !COMMIT_SHA.test(context.baseSha)) {
    throw new Error("The impact artifact does not match the current pull request");
  }
  const changedFiles = paths(input.changedFiles);
  const affectedLookupOmitted = count(input.affectedLookupOmitted);
  if (!Array.isArray(input.cycles) || affectedLookupOmitted > changedFiles.length) {
    throw new Error("The impact artifact contains invalid analysis results");
  }
  return renderComment(buildReport({
    context: {
      ...expected,
      baseSha: context.baseSha,
      analyzedAt: new Date().toISOString(),
      analyzer: ANALYZER,
      traversalDepth: TRAVERSAL_DEPTH,
    },
    changedFiles,
    affectedTests: paths(input.affectedTests),
    affectedLookupOmitted,
    cycles: input.cycles.map(paths),
    index: indexSummary(input.index),
    note: null,
  }));
}
