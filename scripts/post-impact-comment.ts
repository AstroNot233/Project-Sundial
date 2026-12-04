// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

import { REPORT_MARKER } from "./impact-report.ts";

const MAX_COMMENT_LENGTH = 60_000;
const COMMIT_SHA = /^[a-f0-9]{40}$/;

type GitHub = (args: readonly string[], input?: string) => string;

interface PullRequestTarget {
  readonly repository: string;
  readonly pullRequest: number;
  readonly headSha: string;
  readonly baseSha: string;
}

function required(name: string): string {
  const value = process.env[name];
  if (!value) {
    throw new Error(`${name} is not set`);
  }
  return value;
}

/// Links to the full artifact when the report is too long for a comment.
export function impactComment(markdown: string, runUrl: string, headSha: string): string {
  const link = `[Full impact report for commit \`${headSha}\`](${runUrl}#artifacts)`;
  const body = `${markdown.trimEnd()}\n\n${link}`;
  return body.length <= MAX_COMMENT_LENGTH ? body :
    `${REPORT_MARKER}\n## Impact analysis\n\nThe report exceeds the comment size limit.\n\n${link}`;
}

function existingCommentId(gh: GitHub, target: PullRequestTarget): string | undefined {
  const output = gh([
    "api", `repos/${target.repository}/issues/${String(target.pullRequest)}/comments`, "--paginate", "--jq",
    `.[] | select(.user.login == "github-actions[bot]" and (.body | startswith(${JSON.stringify(REPORT_MARKER)}))) | .id`,
  ]);
  return output.split("\n").map((line) => line.trim()).find(Boolean);
}

function current(gh: GitHub, target: PullRequestTarget): boolean {
  const sha = gh([
    "api", `repos/${target.repository}/pulls/${String(target.pullRequest)}`, "--jq",
    'select(.state == "open") | [.head.sha, .base.sha] | join(" ")',
  ]).trim();
  return sha === `${target.headSha} ${target.baseSha}`;
}

/// Rechecks the commit after writing because GitHub cannot condition a comment
/// update on the PR head. Jobs publishing to the same PR are serialized.
export function publish(gh: GitHub, target: PullRequestTarget, body: string): void {
  const commentId = existingCommentId(gh, target);
  if (!current(gh, target)) {
    console.log("Skipping impact publication because the pull request changed.");
    return;
  }

  const repo = `repos/${target.repository}`;
  const endpoint = commentId === undefined ? `${repo}/issues/${String(target.pullRequest)}/comments` :
    `${repo}/issues/comments/${commentId}`;
  const method = commentId === undefined ? "POST" : "PATCH";
  const writtenId = gh(["api", "--method", method, endpoint, "--input", "-", "--jq", ".id"],
    JSON.stringify({ body })).trim();
  if (!current(gh, target)) {
    gh(["api", "--method", "PATCH", `${repo}/issues/comments/${writtenId}`, "--input", "-"], JSON.stringify({
      body: `${REPORT_MARKER}\n## Impact analysis\n\nThe pull request changed while this report was being published.`,
    }));
  }
}

function main(): void {
  const repository = required("GITHUB_REPOSITORY");
  const pullRequest = Number(required("PR_NUMBER"));
  const headSha = required("EXPECTED_HEAD_SHA");
  const baseSha = required("EXPECTED_BASE_SHA");
  if (!Number.isSafeInteger(pullRequest) || pullRequest <= 0 || !COMMIT_SHA.test(headSha) || !COMMIT_SHA.test(baseSha)) {
    throw new Error("Expected a pull request number and its base and head commit SHAs");
  }
  required("GH_TOKEN");
  const markdown = readFileSync(required("IMPACT_REPORT"), "utf8");
  if (!markdown.startsWith(REPORT_MARKER)) {
    throw new Error("The impact report is missing its comment marker");
  }
  const runUrl = `https://github.com/${repository}/actions/runs/${required("GITHUB_RUN_ID")}`;
  const gh: GitHub = (args, input) => execFileSync("gh", args, { encoding: "utf8", input, windowsHide: true });
  publish(gh, { repository, pullRequest, headSha, baseSha }, impactComment(markdown, runUrl, headSha));
}

if (import.meta.main) {
  main();
}
