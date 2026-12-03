// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { isDeepStrictEqual } from "node:util";
import {
  adjacentWeek, aggregate, DIRECTIONS, movement,
} from "./tech-debt-ledger.ts";
import type { ClosedEntry, Exemption, Ledger, OpenEntry } from "./tech-debt-ledger.ts";
import type { Baseline } from "./ratchet-baseline.ts";

const WEEKLY_QUOTA = 3;
const MAX_HOTFIXES = 2;

function hotfixes(ledger: Ledger, week: string): number {
  return ledger.exemptions.filter((record) => record.week === week && record.label === "hotfix").length;
}

export function audit(ledger: Ledger, targetWeek: string): WeeklyAudit {
  const paused = ledger.pauses.some(({ week }) => week === targetWeek);
  const enforced = targetWeek >= adjacentWeek(ledger.startWeek, "next") && !paused;
  const carryOver = hotfixes(ledger, adjacentWeek(targetWeek, "previous"));
  const closures = ledger.entries.filter((entry): entry is ClosedEntry =>
    entry.status === "closed" && (entry.settlesWeek ?? entry.closedWeek) === targetWeek,
  );
  const quota = WEEKLY_QUOTA + carryOver;
  const missing = Math.max(0, quota - closures.length);
  return { week: targetWeek, quota, carryOver, closures, missing, paused, enforced };
}

function savedFields(entry: OpenEntry | ClosedEntry): OpenEntry {
  const { id, kind, metric, openedWeek, author, issue, severity, effort } = entry;
  return { id, kind, metric, openedWeek, author, issue, severity, effort, status: "open" };
}

function newClosures(base: Ledger, candidate: Ledger, currentWeek: string): ClosedEntry[] {
  const previous = new Map(base.entries.map((entry) => [entry.id, entry]));
  const closures: ClosedEntry[] = [];
  for (const entry of candidate.entries) {
    const original = previous.get(entry.id);
    previous.delete(entry.id);
    if (original === undefined) {
      if (entry.status !== "open" || entry.openedWeek !== currentWeek) {
        throw new Error(`${entry.id} must be registered open in the current week`);
      }
      continue;
    }
    if (original.status === "closed" || entry.status === "open") {
      if (!isDeepStrictEqual(original, entry)) {
        throw new Error(`${entry.id} is immutable after registration`);
      }
      continue;
    }
    if (!isDeepStrictEqual(original, savedFields(entry)) || entry.closedWeek !== currentWeek) {
      throw new Error(`${entry.id} must preserve its registration and close in the current week`);
    }
    closures.push(entry);
  }
  if (previous.size !== 0) {
    throw new Error("The debt ledger cannot remove registered entries");
  }
  return closures;
}

function addedRecords<T>(previous: readonly T[], current: readonly T[], key: (value: T) => string | number): T[] {
  const records = new Map(current.map((record) => [key(record), record]));
  for (const record of previous) {
    const id = key(record);
    if (!isDeepStrictEqual(record, records.get(id))) {
      throw new Error(`Cannot change or remove approved ledger record ${String(id)}`);
    }
    records.delete(id);
  }
  return [...records.values()];
}

export interface PullRequest {
  readonly number: number;
  readonly author: string;
  readonly labels: readonly string[];
  readonly currentWeek: string;
}

export interface WeeklyAudit {
  readonly week: string;
  readonly quota: number;
  readonly carryOver: number;
  readonly closures: readonly ClosedEntry[];
  readonly missing: number;
  readonly paused: boolean;
  readonly enforced: boolean;
}

interface PullRequestChanges {
  readonly closures: readonly ClosedEntry[];
  readonly exemption: Exemption | undefined;
  readonly result: WeeklyAudit;
}

function validateApprovals(base: Ledger, candidate: Ledger, pr: PullRequest): Exemption | undefined {
  for (const pause of addedRecords(base.pauses, candidate.pauses, ({ week }) => week)) {
    if (pause.approvedWeek !== pr.currentWeek || pause.approvedBy === pr.author) {
      throw new Error("A pause requires a separate approver and must be recorded in its approval week");
    }
  }
  const exemptions = addedRecords(base.exemptions, candidate.exemptions, ({ pr: number }) => number);
  for (const exemption of exemptions) {
    if (exemption.pr !== pr.number || exemption.week !== pr.currentWeek
        || exemption.approvedBy === pr.author || !pr.labels.includes(exemption.label)) {
      throw new Error("An exemption requires the matching PR label, current week and a separate approver");
    }
  }
  if (hotfixes(candidate, pr.currentWeek) > MAX_HOTFIXES) {
    throw new Error(`At most ${String(MAX_HOTFIXES)} hotfix deferrals are allowed per ISO week`);
  }
  return exemptions[0];
}

export function pullRequestChanges(base: Ledger, candidate: Ledger, pr: PullRequest): PullRequestChanges {
  if (base.startWeek !== candidate.startWeek) {
    throw new Error("The enforcement start week is immutable after activation");
  }
  const exemption = validateApprovals(base, candidate, pr);
  const closures = newClosures(base, candidate, pr.currentWeek);
  const previousWeek = adjacentWeek(pr.currentWeek, "previous");
  const previous = audit(base, previousWeek);
  const settlements = closures.filter(({ settlesWeek }) => settlesWeek !== undefined);
  if (settlements.some(({ settlesWeek }) => settlesWeek !== previousWeek)
      || settlements.length > previous.missing || (settlements.length > 0 && !previous.enforced)) {
    throw new Error("Late credit can only settle the outstanding quota from the previous week");
  }
  for (const closure of closures) {
    if (closure.verifiedBy === pr.author) {
      throw new Error(`${closure.id} requires review by someone other than the PR author`);
    }
  }
  return { closures, exemption, result: audit(candidate, previousWeek) };
}

function number(baseline: Baseline, metric: string): number {
  const value = baseline.numbers.get(metric);
  if (value === undefined) {
    throw new Error(`Missing ratchet metric ${metric}`);
  }
  return value;
}

export function validateRatchetCredit(closures: readonly ClosedEntry[], base: Baseline, candidate: Baseline): void {
  if (closures.length === 0) {
    return;
  }
  if (base.counterVersion !== candidate.counterVersion) {
    throw new Error("Debt credit requires the same ratchet counter version on both sides");
  }
  const delta = new Map<string, number>();
  for (const metric of DIRECTIONS.keys()) {
    const change = movement(metric, number(base, metric), number(candidate, metric));
    if (change < 0) {
      throw new Error(`Debt credit requires no ratchet regressions. ${metric} regressed`);
    }
    delta.set(metric, change);
  }
  for (const entry of closures) {
    const { metric } = entry;
    if (entry.before !== number(base, metric) || entry.after !== number(candidate, metric)) {
      throw new Error(`${entry.id} values must match the base and candidate ratchet baselines`);
    }
    for (const key of new Set([metric, aggregate(metric)])) {
      const remaining = (delta.get(key) ?? 0) - 1;
      if (remaining < 0) {
        throw new Error(`${entry.id} has insufficient net improvement in ${key}`);
      }
      delta.set(key, remaining);
    }
  }
}
