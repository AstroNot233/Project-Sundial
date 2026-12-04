// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { appendFileSync } from "node:fs";
import { setTimeout } from "node:timers/promises";
import { git } from "./tech-debt-evidence.ts";
import { isoWeek } from "./tech-debt-ledger.ts";
import { checkPullRequest } from "./tech-debt.ts";
import type { PullRequest } from "./tech-debt-policy.ts";

const API = "https://api.github.com";
const SHA = /^[a-f0-9]{40}$/;
const HTTP_NOT_FOUND = 404;
const HTTP_RETRY = 500;
const REQUEST_TRIES = 3;
const MERGE_RETRY_MS = 2000;
const REQUEST_TIMEOUT_MS = 15000;
const STATUS_CONTEXT = "Weekly debt quota";
const GITHUB_ACTIONS_APP_ID = 15368;
type JsonObject = Record<string, unknown>;
type Status = "success" | "failure" | "pending" | "error";

class Pending extends Error {}
class GitHubReadError extends Error {}

function object(value: unknown): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("Expected a GitHub API object");
  }
  return Object.fromEntries(Object.entries(value));
}

function text(value: unknown): string {
  if (typeof value !== "string") {
    throw new Error("Expected text in GitHub API data");
  }
  return value;
}

function sha(value: unknown): string {
  const commit = text(value);
  if (!SHA.test(commit)) {
    throw new Error("Invalid GitHub commit SHA");
  }
  return commit;
}

function prNumber(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
    throw new Error("Invalid GitHub pull request number");
  }
  return value;
}

class GitHub {
  private readonly repo: string;
  private readonly headers: Readonly<Record<string, string>>;

  constructor(repo: string, token: string) {
    if (!/^[\w.-]+\/[\w.-]+$/.test(repo) || !token) {
      throw new Error("GITHUB_REPOSITORY and GH_TOKEN are required");
    }
    this.repo = repo;
    this.headers = { authorization: `Bearer ${token}`, accept: "application/vnd.github+json", "content-type": "application/json" };
  }

  async request(path: string, body?: JsonObject): Promise<Response> {
    for (let attempt = 1; ; attempt += 1) {
      try {
        const options: RequestInit = body === undefined ? {} : {
          method: "POST", body: JSON.stringify(body),
        };
        const response = await fetch(`${API}/repos/${this.repo}${path}`, {
          ...options, headers: this.headers, signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        if (body !== undefined || response.status < HTTP_RETRY || attempt === REQUEST_TRIES) {
          return response;
        }
        await response.body?.cancel();
      } catch (error) {
        if (body !== undefined || attempt === REQUEST_TRIES) {
          throw error;
        }
      }
      await setTimeout(MERGE_RETRY_MS);
    }
  }

  async read(path: string): Promise<unknown> {
    const response = await this.request(path);
    if (!response.ok) {
      throw new GitHubReadError(`GitHub returned ${String(response.status)} for ${path}`);
    }
    return response.json();
  }

  async list(path: string): Promise<JsonObject[]> {
    const results: JsonObject[] = [];
    const separator = path.includes("?") ? "&" : "?";
    for (let page = 1; ; page += 1) {
      const response = await this.request(`${path}${separator}per_page=100&page=${String(page)}`);
      if (!response.ok) {
        throw new GitHubReadError(`GitHub returned ${String(response.status)} for ${path}`);
      }
      const data: unknown = await response.json();
      if (!Array.isArray(data)) {
        throw new Error(`Expected a GitHub list for ${path}`);
      }
      results.push(...data.map(object));
      if (!response.headers.get("link")?.includes('rel="next"')) {
        return results;
      }
    }
  }

  async maintainer(login: string): Promise<boolean> {
    const response = await this.request(`/collaborators/${encodeURIComponent(login)}/permission`);
    if (response.status === HTTP_NOT_FOUND) {
      return false;
    }
    if (!response.ok) {
      throw new GitHubReadError(`GitHub could not verify maintainer permission for ${login}`);
    }
    const data = object(await response.json());
    return data.role_name === "admin" || data.role_name === "maintain";
  }

  async quotaRequired(): Promise<boolean> {
    const rules = await this.list("/rules/branches/main");
    return rules.some((rule) => {
      if (rule.type !== "required_status_checks") {
        return false;
      }
      const checks = object(rule.parameters).required_status_checks;
      return Array.isArray(checks) && checks.map(object).some((check) =>
        check.context === STATUS_CONTEXT && check.integration_id === GITHUB_ACTIONS_APP_ID);
    });
  }

  async publish(head: string, state: Status, details: string, verify?: () => Promise<void>): Promise<void> {
    const current = state !== "error" && await this.isPublished(head, state, details);
    await verify?.();
    if (current) {
      return;
    }
    const response = await this.request(`/statuses/${head}`, {
      context: STATUS_CONTEXT, state, description: details,
    });
    if (!response.ok) {
      throw new Error(`GitHub refused the debt status with HTTP ${String(response.status)}`);
    }
  }

  private async isPublished(head: string, state: Status, details: string): Promise<boolean> {
    const { statuses } = object(await this.read(`/commits/${head}/status`));
    if (!Array.isArray(statuses)) {
      throw new Error("GitHub did not return commit statuses");
    }
    const prior = statuses.map(object).find(({ context }) => context === STATUS_CONTEXT);
    return prior?.state === state && prior.description === details;
  }
}

export function approvalLogins(reviews: readonly JsonObject[], head: string): ReadonlySet<string> {
  const latest = new Map<string, boolean>();
  const ordered = [...reviews].sort((left, right) => reviewTime(left) - reviewTime(right)
    || Number(left.id) - Number(right.id));
  for (const review of ordered) {
    if (review.user === null || review.user === undefined) {
      continue;
    }
    const reviewer = object(review.user);
    if (reviewer.type !== "User") {
      continue;
    }
    const login = text(reviewer.login).toLowerCase();
    if (review.state === "APPROVED") {
      latest.set(login, review.commit_id === head);
    } else if (review.state === "CHANGES_REQUESTED" || review.state === "DISMISSED") {
      latest.set(login, false);
    }
  }
  return new Set([...latest].filter(([, approved]) => approved).map(([login]) => login));
}

function reviewTime(review: JsonObject): number {
  return typeof review.submitted_at === "string" ? Date.parse(review.submitted_at) : 0;
}

interface Candidate {
  readonly number: number;
  readonly base: string;
  readonly head: string;
  readonly merge: string;
  readonly author: string;
  readonly createdAt: string;
  readonly labels: string[];
}

function targetsMain(data: JsonObject): boolean {
  return data.state === "open" && object(data.base).ref === "main";
}

function candidate(data: JsonObject): Candidate {
  const number = prNumber(data.number);
  if (data.mergeable !== null && typeof data.mergeable !== "boolean") {
    throw new Error("GitHub did not return pull request mergeability");
  }
  if (data.mergeable !== true || data.merge_commit_sha === null) {
    throw new Pending(`GitHub is preparing the merge tree for PR #${String(number)}`);
  }
  const labels = data.labels;
  if (!Array.isArray(labels)) {
    throw new Error("GitHub did not return pull request labels");
  }
  return {
    number, base: sha(object(data.base).sha), head: sha(object(data.head).sha), merge: sha(data.merge_commit_sha),
    author: text(object(data.user).login).toLowerCase(), createdAt: text(data.created_at),
    labels: labels.map((label: unknown) => text(object(label).name)).sort(),
  };
}

async function pullRequest(api: GitHub, item: Candidate): Promise<PullRequest> {
  const reviews = await api.list(`/pulls/${String(item.number)}/reviews`);
  const approvedBy = approvalLogins(reviews, item.head);
  const eligible = await Promise.all([...approvedBy].map(async (login) => ({ login, valid: await api.maintainer(login) })));
  return { ...item, currentWeek: isoWeek(new Date()), openedWeek: isoWeek(new Date(item.createdAt)),
    approvedBy, approvedByMaintainers: new Set(eligible.filter(({ valid }) => valid).map(({ login }) => login)) };
}

function fetchMergeRef(root: string, ref: string, shallow: boolean): void {
  try {
    git(root, ["fetch", "--no-tags", ...(shallow ? ["--depth=2"] : []), "origin", ref]);
  } catch (error) {
    if (String(error).includes("couldn't find remote ref")) {
      throw new Pending("The GitHub merge tree changed during evaluation");
    }
    throw error;
  }
}

function mergeTree(root: string, item: Candidate): string {
  const ref = `refs/pull/${String(item.number)}/merge`;
  const shallow = git(root, ["rev-parse", "--is-shallow-repository"]).trim() === "true";
  fetchMergeRef(root, ref, shallow);
  const merge = sha(git(root, ["rev-parse", "FETCH_HEAD"]).trim());
  if (merge !== item.merge || git(root, ["rev-parse", `${merge}^1`]).trim() !== item.base
      || git(root, ["rev-parse", `${merge}^2`]).trim() !== item.head) {
    throw new Pending("The GitHub merge tree changed during evaluation");
  }
  return merge;
}

async function verifyCurrent(api: GitHub, item: Candidate, pr: PullRequest): Promise<void> {
  const data = object(await api.read(`/pulls/${String(item.number)}`));
  if (!targetsMain(data) || JSON.stringify(item) !== JSON.stringify(candidate(data))) {
    throw new Pending("Pull request state changed while the quota was checked");
  }
  const verified = await pullRequest(api, item);
  if (pr.currentWeek !== verified.currentWeek
      || !sameApprovals(pr.approvedBy, verified.approvedBy)
      || !sameApprovals(pr.approvedByMaintainers, verified.approvedByMaintainers)) {
    throw new Pending("The week or approval state changed during evaluation");
  }
  const main = object(await api.read("/git/ref/heads/main"));
  if (sha(object(main.object).sha) !== item.base) {
    throw new Pending("The main branch changed while the quota was checked");
  }
}

function sameApprovals(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  return left.size === right.size && [...left].every((login) => right.has(login));
}

function isComputingMergeTree(data: JsonObject): boolean {
  return targetsMain(data) && (data.mergeable === null || (data.mergeable === true && data.merge_commit_sha === null));
}

async function reportConflict(api: GitHub, number: number, head: string, publish: boolean): Promise<void> {
  if (!publish) {
    throw new Error(`Pull request #${String(number)} conflicts with main`);
  }
  await api.publish(head, "failure", "Pull request conflicts with main", async () => {
    const data = object(await api.read(`/pulls/${String(number)}`));
    if (!targetsMain(data) || sha(object(data.head).sha) !== head || data.mergeable !== false) {
      throw new Pending("Pull request state changed while conflicts were checked");
    }
  });
  process.stderr.write(`PR #${String(number)} conflicts with main\n`);
}

async function readPullRequest(api: GitHub, number: number): Promise<JsonObject> {
  const path = `/pulls/${String(number)}`;
  let data = object(await api.read(path));
  for (let attempt = 1; isComputingMergeTree(data) && attempt < REQUEST_TRIES; attempt += 1) {
    await setTimeout(MERGE_RETRY_MS);
    data = object(await api.read(path));
  }
  return data;
}

async function refresh(api: GitHub, root: string, number: number, fallbackHead: string, publish: boolean): Promise<void> {
  let head = fallbackHead;
  let checkedCandidate = false;
  try {
    const data = await readPullRequest(api, number);
    if (!targetsMain(data)) {
      return;
    }
    head = sha(object(data.head).sha);
    if (!publish && head !== fallbackHead) {
      throw new Pending("The pull request head changed after CI started");
    }
    if (data.mergeable === false) {
      await reportConflict(api, number, head, publish);
      return;
    }
    const item = candidate(data);
    if (git(root, ["rev-parse", "HEAD"]).trim() !== item.base && publish) {
      throw new Pending("The trusted checkout is behind main");
    }
    const tree = mergeTree(root, item);
    const pr = await pullRequest(api, item);
    checkedCandidate = true;
    const allowed = checkPullRequest(root, item.base, tree, pr);
    if (publish) {
      await api.publish(head, allowed ? "success" : "failure",
        allowed ? "Weekly debt quota satisfied" : "Weekly debt quota shortfall", () => verifyCurrent(api, item, pr));
    } else {
      await verifyCurrent(api, item, pr);
      if (!allowed) {
        throw new Error("Weekly debt quota shortfall");
      }
    }
  } catch (error) {
    if (publish) {
      const prFailure = checkedCandidate && !(error instanceof GitHubReadError);
      const state: Status = error instanceof Pending ? "pending" : prFailure ? "failure" : "error";
      const details = state === "pending" ? "Waiting for current GitHub pull request state" : "Weekly debt quota could not be verified";
      await api.publish(head, state, details);
      if (state !== "error") {
        process.stderr.write(`${String(error)}\n`);
        return;
      }
    }
    throw error;
  }
}

async function discover(api: GitHub): Promise<void> {
  const explicit = process.env.DEBT_PR_NUMBER;
  const explicitHead = process.env.DEBT_SIGNAL_PR_HEAD;
  const signal = process.env.GITHUB_EVENT_NAME === "workflow_run";
  let targets: { number: number; head: string }[];
  if (explicit && explicitHead && signal) {
    targets = [{ number: prNumber(Number(explicit)), head: sha(explicitHead) }];
  } else {
    const prs = await api.list("/pulls?state=open&base=main");
    targets = prs.filter((data) => !signal || matchesSignal(object(data.head)))
      .map((data) => ({ number: prNumber(data.number), head: sha(object(data.head).sha) }));
  }
  const output = process.env.GITHUB_OUTPUT;
  if (!output) {
    throw new Error("GITHUB_OUTPUT is required for discovery");
  }
  appendFileSync(output, `targets=${JSON.stringify(targets)}\n`);
}

function matchesSignal(head: JsonObject): boolean {
  return head.repo !== null && head.repo !== undefined
    && String(object(head.repo).id) === process.env.DEBT_SIGNAL_REPO
    && head.ref === process.env.DEBT_SIGNAL_BRANCH;
}

async function main(): Promise<void> {
  const api = new GitHub(process.env.GITHUB_REPOSITORY ?? "", process.env.GH_TOKEN ?? "");
  const [, , command] = process.argv;
  if (command === "discover") {
    await discover(api);
    return;
  }
  if (command !== "refresh" && command !== "verify") {
    throw new Error("Expected discover, refresh or verify");
  }
  if (command === "verify" && await api.quotaRequired()) {
    process.stdout.write("The main ruleset requires the live weekly debt status.\n");
    return;
  }
  await refresh(api, process.cwd(), prNumber(Number(process.env.DEBT_PR_NUMBER)),
    sha(process.env.DEBT_HEAD_SHA), command === "refresh");
}

if (import.meta.main) {
  await main();
}
