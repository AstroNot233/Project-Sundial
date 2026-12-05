// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { appendFileSync } from "node:fs";
import { setTimeout } from "node:timers/promises";
import { GitHub, object, prNumber, sha, text } from "./tech-debt-client.ts";
import type { JsonObject, Status } from "./tech-debt-client.ts";
import { git } from "./tech-debt-evidence.ts";
import { DebtValidationError, isoWeek } from "./tech-debt-ledger.ts";
import { checkPullRequest } from "./tech-debt.ts";
import type { PullRequest } from "./tech-debt-policy.ts";

const REQUEST_TRIES = 3;
const MERGE_RETRY_MS = 2000;

class Pending extends Error {}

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

interface PullRequestRefs {
  readonly number: number;
  readonly baseRef: string;
  readonly base: string;
  readonly head: string;
}

function openRefs(data: JsonObject, number: number): PullRequestRefs | undefined {
  if (prNumber(data.number) !== number) {
    throw new Error("GitHub returned a different pull request");
  }
  if (data.state === "closed") {
    return undefined;
  }
  if (data.state !== "open") {
    throw new Error("GitHub did not return a pull request state");
  }
  const base = object(data.base);
  return { number, baseRef: text(base.ref), base: sha(base.sha), head: sha(object(data.head).sha) };
}

function mergeability(data: JsonObject): boolean | null {
  if (data.mergeable !== null && typeof data.mergeable !== "boolean") {
    throw new Error("GitHub did not return pull request mergeability");
  }
  return data.mergeable;
}

function candidate(data: JsonObject, { number, base, head }: PullRequestRefs): Candidate {
  if (mergeability(data) !== true || data.merge_commit_sha === null) {
    throw new Pending(`GitHub has no current merge tree for PR #${String(number)}`);
  }
  const labels = data.labels;
  if (!Array.isArray(labels)) {
    throw new Error("GitHub did not return pull request labels");
  }
  return {
    number, base, head, merge: sha(data.merge_commit_sha),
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
  const refs = openRefs(data, item.number);
  if (!refs || refs.baseRef !== "main" || JSON.stringify(item) !== JSON.stringify(candidate(data, refs))) {
    throw new Pending("Pull request state changed while the quota was checked");
  }
  const verified = await pullRequest(api, item);
  if (pr.currentWeek !== verified.currentWeek
      || !sameApprovals(pr.approvedBy, verified.approvedBy)
      || !sameApprovals(pr.approvedByMaintainers, verified.approvedByMaintainers)) {
    throw new Pending("The week or approval state changed during evaluation");
  }
  if (await api.mainHead() !== item.base || item.head === item.base) {
    throw new Pending("The main branch changed while the quota was checked");
  }
}

function sameApprovals(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  return left.size === right.size && [...left].every((login) => right.has(login));
}

async function clearRetargeted(api: GitHub, refs: PullRequestRefs): Promise<void> {
  const { number, head } = refs;
  await api.publish(number, head, "success", "Pull request does not target main", async () => {
    const openPulls = await api.list("/pulls?state=open");
    if (openPulls.some((pr) => prNumber(pr.number) !== number && sha(object(pr.head).sha) === head)
        || await api.mainHead() === head) {
      throw new Pending("The head is still used by main or a pull request targeting main");
    }
    const current = openRefs(object(await api.read(`/pulls/${String(number)}`)), number);
    if (!current || current.baseRef !== refs.baseRef || current.base !== refs.base || current.head !== head) {
      throw new Pending("Pull request target changed while clearing debt status");
    }
  }, true);
}

async function reportConflict(api: GitHub, { number, base, head }: PullRequestRefs, publish: boolean): Promise<void> {
  const verify = async (): Promise<void> => {
    const data = object(await api.read(`/pulls/${String(number)}`));
    const current = openRefs(data, number);
    if (!current || current.baseRef !== "main" || current.base !== base || current.head !== head
        || mergeability(data) !== false || await api.mainHead() !== base || head === base) {
      throw new Pending("Pull request state changed while conflicts were checked");
    }
  };
  if (!publish) {
    await verify();
    throw new Error(`Pull request #${String(number)} conflicts with main`);
  }
  await api.publish(number, head, "failure", "Pull request conflicts with main", verify);
  process.stderr.write(`PR #${String(number)} conflicts with main\n`);
}

async function readPullRequest(api: GitHub, number: number, initial: JsonObject): Promise<JsonObject> {
  const path = `/pulls/${String(number)}`;
  let data = initial;
  for (let attempt = 1; attempt < REQUEST_TRIES; attempt += 1) {
    if (openRefs(data, number)?.baseRef !== "main") {
      break;
    }
    const mergeable = mergeability(data);
    if (mergeable !== null && (!mergeable || data.merge_commit_sha !== null)) {
      break;
    }
    await setTimeout(MERGE_RETRY_MS);
    data = object(await api.read(path));
  }
  return data;
}

function evaluateQuota(root: string, item: Candidate, tree: string, pr: PullRequest): Error | undefined {
  try {
    return checkPullRequest(root, item.base, tree, pr) ? undefined : new Error("Weekly debt quota shortfall");
  } catch (error) {
    if (!(error instanceof DebtValidationError)) {
      throw error;
    }
    return error;
  }
}

async function checkQuota(api: GitHub, root: string, item: Candidate, publish: boolean): Promise<void> {
  if (publish && git(root, ["rev-parse", "HEAD"]).trim() !== item.base) {
    throw new Pending("The trusted checkout is behind main");
  }
  const tree = mergeTree(root, item);
  const pr = await pullRequest(api, item);
  const failure = evaluateQuota(root, item, tree, pr);
  const verify = (): Promise<void> => verifyCurrent(api, item, pr);
  if (publish) {
    const details = failure instanceof DebtValidationError ? "Pull request debt validation failed"
      : failure?.message ?? "Weekly debt quota satisfied";
    await api.publish(item.number, item.head, failure === undefined ? "success" : "failure", details, verify);
    if (failure !== undefined) {
      process.stderr.write(`${failure.message}\n`);
    }
  } else {
    await verify();
    if (failure !== undefined) {
      throw failure;
    }
  }
}

async function publishIncomplete(
  api: GitHub, number: number, head: string, refs: PullRequestRefs | undefined,
  state: Status, details: string, initialLookupFailed: boolean,
): Promise<void> {
  try {
    await api.publish(number, head, state, details, async () => {
      const data = initialLookupFailed
        ? (await api.list("/pulls?state=open&base=main")).find((entry) => entry.number === number)
        : object(await api.read(`/pulls/${String(number)}`));
      const current = data && openRefs(data, number);
      const main = await api.mainHead();
      if (current?.baseRef !== "main" || current.head !== head
          || (refs && current.base !== refs.base) || current.base !== main) {
        throw new Pending("Pull request is no longer eligible for a debt status");
      }
    });
  } catch (error) {
    if (!(error instanceof Pending)) {
      throw error;
    }
  }
}

async function refresh(api: GitHub, root: string, number: number, expectedHead: string, publish: boolean): Promise<void> {
  let refs: PullRequestRefs | undefined;
  try {
    const initial = object(await api.read(`/pulls/${String(number)}`));
    refs = openRefs(initial, number);
    const data = await readPullRequest(api, number, initial);
    refs = openRefs(data, number);
    if (!refs || refs.baseRef !== "main") {
      if (refs && publish) {
        await clearRetargeted(api, refs);
      }
      return;
    }
    if (!publish && refs.head !== expectedHead) {
      throw new Pending("The pull request head changed after CI started");
    }
    if (mergeability(data) === false) {
      await reportConflict(api, refs, publish);
      return;
    }
    await checkQuota(api, root, candidate(data, refs), publish);
  } catch (error) {
    if (publish && (!refs || refs.baseRef === "main")) {
      const pending = error instanceof Pending;
      try {
        await publishIncomplete(api, number, refs?.head ?? expectedHead, refs, pending ? "pending" : "error",
          pending ? "Waiting for current GitHub pull request state" : "Weekly debt quota could not be verified", !refs);
      } catch (statusError) {
        throw new AggregateError([error, statusError], "Could not evaluate or report the weekly debt status", { cause: statusError });
      }
    }
    if (publish && error instanceof Pending) {
      process.stderr.write(`${String(error)}\n`);
      return;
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
    const prs = await api.list(signal ? "/pulls?state=open" : "/pulls?state=open&base=main");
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
