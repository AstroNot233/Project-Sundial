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
type JsonObject = Record<string, unknown>;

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
      throw new Error(`GitHub returned ${String(response.status)} for ${path}`);
    }
    return response.json();
  }

  async list(path: string): Promise<JsonObject[]> {
    const results: JsonObject[] = [];
    const separator = path.includes("?") ? "&" : "?";
    for (let page = 1; ; page += 1) {
      const response = await this.request(`${path}${separator}per_page=100&page=${String(page)}`);
      if (!response.ok) {
        throw new Error(`GitHub returned ${String(response.status)} for ${path}`);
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
      throw new Error(`GitHub could not verify maintainer permission for ${login}`);
    }
    const data = object(await response.json());
    return data.role_name === "admin" || data.role_name === "maintain";
  }

  async publish(head: string, allowed: boolean, details: string): Promise<void> {
    const state = allowed ? "success" : "failure";
    const combined = object(await this.read(`/commits/${head}/status`));
    const statuses = combined.statuses;
    if (!Array.isArray(statuses)) {
      throw new Error("GitHub did not return commit statuses");
    }
    const prior = statuses.map(object).find(({ context }) => context === STATUS_CONTEXT);
    if (prior?.state === state && prior.description === details) {
      return;
    }
    const response = await this.request(`/statuses/${head}`, {
      context: STATUS_CONTEXT, state, description: details,
    });
    if (!response.ok) {
      throw new Error(`GitHub refused the debt status with HTTP ${String(response.status)}`);
    }
  }
}

export function approvalLogins(reviews: readonly JsonObject[], head: string): ReadonlySet<string> {
  const latest = new Map<string, boolean>();
  for (const review of reviews) {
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

interface Candidate {
  readonly number: number;
  readonly base: string;
  readonly head: string;
  readonly merge: string;
  readonly author: string;
  readonly createdAt: string;
  readonly labels: string[];
}

function candidate(data: JsonObject): Candidate | undefined {
  if (data.state !== "open" || object(data.base).ref !== "main") {
    return undefined;
  }
  const number = prNumber(data.number);
  if (data.mergeable !== true || data.merge_commit_sha === null) {
    throw new Error(`GitHub has no current merge tree for PR #${String(number)}`);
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

async function evaluate(api: GitHub, root: string, item: Candidate): Promise<boolean> {
  const ref = `refs/pull/${String(item.number)}/merge`;
  git(root, ["fetch", "--no-tags", "--depth=2", "origin", ref]);
  const merge = sha(git(root, ["rev-parse", "FETCH_HEAD"]).trim());
  if (merge !== item.merge || git(root, ["rev-parse", `${merge}^1`]).trim() !== item.base
      || git(root, ["rev-parse", `${merge}^2`]).trim() !== item.head) {
    throw new Error("The GitHub merge tree changed during evaluation");
  }
  const pr = await pullRequest(api, item);
  const allowed = checkPullRequest(root, item.base, merge, pr);
  const verified = await pullRequest(api, item);
  if (pr.currentWeek !== verified.currentWeek
      || !sameApprovals(pr.approvedBy, verified.approvedBy)
      || !sameApprovals(pr.approvedByMaintainers, verified.approvedByMaintainers)) {
    throw new Error("The week or approval state changed during evaluation");
  }
  return allowed;
}

function sameApprovals(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  return left.size === right.size && [...left].every((login) => right.has(login));
}

async function publishCurrent(api: GitHub, root: string, number: number): Promise<void> {
  const path = `/pulls/${String(number)}`;
  let data = object(await api.read(path));
  for (let attempt = 1; data.mergeable === null && attempt < REQUEST_TRIES; attempt += 1) {
    await setTimeout(MERGE_RETRY_MS);
    data = object(await api.read(path));
  }
  if (data.state !== "open" || object(data.base).ref !== "main") {
    return;
  }
  const head = sha(object(data.head).sha);
  let allowed = false;
  let failed = false;
  try {
    const item = candidate(data);
    if (item !== undefined) {
      allowed = await evaluate(api, root, item);
      const current = candidate(object(await api.read(path)));
      if (JSON.stringify(item) !== JSON.stringify(current)) {
        allowed = false;
        throw new Error("Pull request state changed while the quota was checked");
      }
    }
  } catch (error) {
    process.stderr.write(`PR #${String(number)}: ${error instanceof Error ? error.message : String(error)}\n`);
    failed = true;
  }
  await api.publish(head, allowed, allowed ? "Weekly debt quota satisfied" : "Weekly debt quota or evidence check failed");
  if (failed) {
    throw new Error(`PR #${String(number)} could not be verified`);
  }
}

async function main(): Promise<void> {
  const api = new GitHub(process.env.GITHUB_REPOSITORY ?? "", process.env.GH_TOKEN ?? "");
  const input = process.env.DEBT_PR_NUMBER;
  const numbers = input
    ? [prNumber(Number(input))]
    : (await api.list("/pulls?state=open&base=main")).map(({ number }) => prNumber(number));
  const failures: number[] = [];
  for (const number of numbers) {
    try {
      await publishCurrent(api, process.cwd(), number);
    } catch (error) {
      failures.push(number);
      process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    }
  }
  const summary = process.env.GITHUB_STEP_SUMMARY;
  if (summary) {
    appendFileSync(summary, `Evaluated ${String(numbers.length)} pull requests. API or verification errors: ${failures.join(", ") || "none"}.\n`);
  }
  process.exitCode = failures.length === 0 ? 0 : 1;
}

if (import.meta.main) {
  await main();
}
