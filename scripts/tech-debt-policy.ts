// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { isDeepStrictEqual } from "node:util";
import {
  adjacentWeek, aggregate, DebtValidationError, DIRECTIONS, exemptionKey, movement,
} from "./tech-debt-ledger.ts";
import type { ClosedEntry, Exemption, Ledger, OpenEntry } from "./tech-debt-ledger.ts";
import type { MetricValue } from "./ratchet-types.ts";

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

function recordedDuringPR(week: string, pr: PullRequest): boolean {
  return week >= pr.openedWeek && week <= pr.currentWeek;
}

function newClosures(base: Ledger, candidate: Ledger, pr: PullRequest): ClosedEntry[] {
  const previous = new Map(base.entries.map((entry) => [entry.id, entry]));
  const closures: ClosedEntry[] = [];
  for (const entry of candidate.entries) {
    const original = previous.get(entry.id);
    previous.delete(entry.id);
    if (original === undefined) {
      if (entry.status !== "open" || !recordedDuringPR(entry.openedWeek, pr)) {
        throw new DebtValidationError(`${entry.id} must be registered open during the pull request`);
      }
      continue;
    }
    if (original.status === "closed" || entry.status === "open") {
      if (!isDeepStrictEqual(original, entry)) {
        throw new DebtValidationError(`${entry.id} is immutable after registration`);
      }
      continue;
    }
    if (!isDeepStrictEqual(original, savedFields(entry)) || !recordedDuringPR(entry.closedWeek, pr)) {
      throw new DebtValidationError(`${entry.id} must preserve its registration and close during the pull request`);
    }
    closures.push(entry);
  }
  if (previous.size !== 0) {
    throw new DebtValidationError("The debt ledger cannot remove registered entries");
  }
  return closures;
}

function addedRecords<T>(previous: readonly T[], current: readonly T[], key: (value: T) => string | number): T[] {
  const records = new Map(current.map((record) => [key(record), record]));
  for (const record of previous) {
    const id = key(record);
    if (!isDeepStrictEqual(record, records.get(id))) {
      throw new DebtValidationError(`Cannot change or remove approved ledger record ${String(id)}`);
    }
    records.delete(id);
  }
  return [...records.values()];
}

export interface PullRequest {
  readonly number: number;
  readonly author: string;
  readonly labels: readonly string[];
  readonly openedWeek: string;
  readonly currentWeek: string;
  readonly approvedBy: ReadonlySet<string>;
  readonly approvedByMaintainers: ReadonlySet<string>;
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
    if (!recordedDuringPR(pause.approvedWeek, pr) || pause.week <= pr.currentWeek
        || pause.approvedBy === pr.author || !pr.approvedByMaintainers.has(pause.approvedBy)) {
      throw new DebtValidationError("A future pause requires an approving review from the named maintainer");
    }
  }
  const exemptions = addedRecords(base.exemptions, candidate.exemptions, exemptionKey);
  for (const exemption of exemptions) {
    if (exemption.pr !== pr.number || !recordedDuringPR(exemption.week, pr) || exemption.approvedBy === pr.author) {
      throw new DebtValidationError("An exemption must reference its pull request, a recorded week and a separate maintainer");
    }
    if (exemption.week === pr.currentWeek && !pr.approvedByMaintainers.has(exemption.approvedBy)) {
      throw new DebtValidationError("An exemption requires an approving review from the named maintainer on the designated PR");
    }
    if (exemption.week === pr.currentWeek && !pr.labels.includes(exemption.label)) {
      throw new DebtValidationError("A new current-week exemption requires its matching GitHub label");
    }
    if (exemption.week < pr.currentWeek && exemption.label === "hotfix") {
      throw new DebtValidationError("Remove the expired hotfix record before merging or renew it for the current week");
    }
  }
  for (const week of new Set(exemptions.map((exemption) => exemption.week))) {
    if (hotfixes(candidate, week) > MAX_HOTFIXES) {
      throw new DebtValidationError(`At most ${String(MAX_HOTFIXES)} hotfix deferrals are allowed per ISO week`);
    }
  }
  return candidate.exemptions.find((exemption) => exemption.pr === pr.number
    && exemption.week === pr.currentWeek && pr.labels.includes(exemption.label)
    && exemption.approvedBy !== pr.author && pr.approvedByMaintainers.has(exemption.approvedBy));
}

export function pullRequestChanges(base: Ledger, candidate: Ledger, pr: PullRequest): PullRequestChanges {
  if (base.startWeek !== candidate.startWeek) {
    throw new DebtValidationError("The enforcement start week is immutable after activation");
  }
  const exemption = validateApprovals(base, candidate, pr);
  const closures = newClosures(base, candidate, pr);
  const previousWeek = adjacentWeek(pr.currentWeek, "previous");
  const previous = audit(base, previousWeek);
  const settlements = closures.filter(({ settlesWeek }) => settlesWeek !== undefined);
  if (settlements.some(({ settlesWeek }) => settlesWeek !== previousWeek)
      || settlements.length > previous.missing || (settlements.length > 0 && !previous.enforced)) {
    throw new DebtValidationError("Late credit can only settle the outstanding quota from the previous week");
  }
  for (const closure of closures) {
    if (closure.closedWeek < pr.currentWeek && closure.settlesWeek === undefined) {
      throw new DebtValidationError(`${closure.id} requires settles_week to credit a previous week`);
    }
    if (closure.verifiedBy === pr.author || !pr.approvedBy.has(closure.verifiedBy)) {
      throw new DebtValidationError(`${closure.id} requires an approving review from the named independent verifier`);
    }
  }
  return { closures, exemption, result: audit(candidate, previousWeek) };
}

function number(metrics: ReadonlyMap<string, MetricValue>, metric: string): number {
  const value = metrics.get(metric)?.actual;
  if (value === undefined) {
    throw new Error(`Missing ratchet metric ${metric}`);
  }
  return value;
}

export function validateRatchetCredit(
  closures: readonly ClosedEntry[],
  base: ReadonlyMap<string, MetricValue>,
  candidate: ReadonlyMap<string, MetricValue>,
): void {
  if (closures.length === 0) {
    return;
  }
  const delta = new Map<string, number>();
  for (const metric of DIRECTIONS.keys()) {
    const change = movement(metric, number(base, metric), number(candidate, metric));
    if (change < 0) {
      throw new DebtValidationError(`Debt credit requires no ratchet regressions. ${metric} regressed`);
    }
    delta.set(metric, change);
  }
  for (const entry of closures) {
    const { metric } = entry;
    if (entry.before !== number(base, metric) || entry.after !== number(candidate, metric)) {
      throw new DebtValidationError(`${entry.id} values must match the base and candidate ratchet baselines`);
    }
    const creditMetric = metric === "duplicate_crate_names" ? "duplicate_extra_versions" : aggregate(metric);
    for (const key of new Set([metric, creditMetric])) {
      const remaining = (delta.get(key) ?? 0) - 1;
      if (remaining < 0) {
        throw new DebtValidationError(`${entry.id} has insufficient net improvement in ${key}`);
      }
      delta.set(key, remaining);
    }
  }
}
