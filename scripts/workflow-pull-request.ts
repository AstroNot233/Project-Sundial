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
  readonly base: { readonly sha: string };
  readonly head: {
    readonly ref: string;
    readonly sha: string;
    readonly repo: { readonly id: number } | null;
  };
}

const COMMIT_SHA = /^[a-f0-9]{40}$/;

/// Use GitHub's associations when present. A fork signal can omit them, so
/// refresh every open PR sharing its source repository, branch and commit.
export function matchingPullRequests(
  run: WorkflowRun,
  candidates: readonly OpenPullRequest[],
  mode: "triage" | "impact",
): OpenPullRequest[] {
  return candidates.filter((pr) =>
    Number.isSafeInteger(pr.number) && pr.number > 0 &&
    COMMIT_SHA.test(pr.base.sha) &&
    pr.head.repo !== null && pr.head.repo.id === run.head_repository?.id &&
    COMMIT_SHA.test(pr.head.sha) && (mode === "triage" || pr.head.sha === run.head_sha) &&
    (run.pull_requests.length === 0 ? pr.head.ref === run.head_branch :
      run.pull_requests.some(({ number }) => number === pr.number)));
}

function openPullRequests(repository: string, run: WorkflowRun, mode: "triage" | "impact"): OpenPullRequest[] {
  if (run.head_repository === null || !COMMIT_SHA.test(run.head_sha)) {
    return [];
  }
  // The GitHub API's head filter requires owner:branch. Query all open PRs
  // when there is an association so that a branch rename can still match.
  const owner = run.head_repository.owner.login;
  const filter = run.pull_requests.length === 0 ? ["-f", `head=${owner}:${run.head_branch}`] : [];
  const response = execFileSync("gh", [
    "api", "--method", "GET", `repos/${repository}/pulls`, "--paginate", "--slurp",
    "-f", "state=open", ...filter,
  ], { encoding: "utf8" });
  const pages = JSON.parse(response) as OpenPullRequest[][];
  return matchingPullRequests(run, pages.flat(), mode);
}

function resolvePullRequest(): void {
  const { GITHUB_EVENT_PATH, GITHUB_OUTPUT, GITHUB_REPOSITORY } = process.env;
  const mode = process.argv[2];
  if (!GITHUB_EVENT_PATH || !GITHUB_OUTPUT || !GITHUB_REPOSITORY) {
    throw new Error("The workflow event, output path and repository are required");
  }
  if (mode !== "triage" && mode !== "impact") {
    throw new Error("Expected triage or impact resolution mode");
  }
  const event = JSON.parse(readFileSync(GITHUB_EVENT_PATH, "utf8")) as { workflow_run: WorkflowRun };
  const targets = openPullRequests(GITHUB_REPOSITORY, event.workflow_run, mode)
    .map((pr) => ({ number: pr.number, head: pr.head.sha, base: pr.base.sha }));
  appendFileSync(GITHUB_OUTPUT, `targets=${JSON.stringify(targets)}\n`);
}

if (import.meta.main) {
  resolvePullRequest();
}
