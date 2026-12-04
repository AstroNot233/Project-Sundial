// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";

interface Association {
  readonly number: number;
}

interface WorkflowRun {
  readonly head_branch: string;
  readonly head_sha: string;
  readonly head_repository: { readonly id: number; readonly owner: { readonly login: string } } | null;
  readonly pull_requests: readonly Association[];
}

interface OpenPullRequest extends Association {
  readonly head: {
    readonly ref: string;
    readonly sha: string;
    readonly repo: { readonly id: number } | null;
  };
}

/// Fork runs can omit their PR association. Match the current GitHub head
/// by repository ID, branch and SHA, and skip when the match is ambiguous.
export function matchingPullRequest(
  run: WorkflowRun,
  candidates: readonly OpenPullRequest[],
): OpenPullRequest | undefined {
  const matches = candidates.filter((pr) =>
    Number.isSafeInteger(pr.number) && pr.number > 0 &&
    pr.head.repo !== null && pr.head.repo.id === run.head_repository?.id &&
    pr.head.ref === run.head_branch && pr.head.sha === run.head_sha &&
    (run.pull_requests.length === 0 || run.pull_requests.some(({ number }) => number === pr.number)));
  return matches.length === 1 ? matches[0] : undefined;
}

function resolvePullRequest(): void {
  const { GITHUB_EVENT_PATH, GITHUB_OUTPUT, GITHUB_REPOSITORY } = process.env;
  if (!GITHUB_EVENT_PATH || !GITHUB_OUTPUT || !GITHUB_REPOSITORY) {
    throw new Error("The workflow event, output path and repository are required");
  }
  const event = JSON.parse(readFileSync(GITHUB_EVENT_PATH, "utf8")) as { workflow_run: WorkflowRun };
  const run = event.workflow_run;
  if (run.head_repository === null || !/^[a-f0-9]{40}$/.test(run.head_sha)) {
    console.log("The workflow run has no available pull request head.");
    return;
  }
  const owner = run.head_repository.owner.login;
  const response = execFileSync("gh", [
    "api", "--method", "GET", `repos/${GITHUB_REPOSITORY}/pulls`, "--paginate", "--slurp",
    "-f", "state=open", "-f", `head=${owner}:${run.head_branch}`,
  ], { encoding: "utf8" });
  const pages = JSON.parse(response) as OpenPullRequest[][];
  const pr = matchingPullRequest(run, pages.flat());
  if (pr === undefined) {
    console.log("The workflow run does not identify one current open pull request.");
    return;
  }
  appendFileSync(GITHUB_OUTPUT, `number=${String(pr.number)}\nhead=${run.head_sha}\n`);
}

if (import.meta.main) {
  resolvePullRequest();
}
