// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { DebtValidationError, LEDGER_PATH } from "./tech-debt-ledger.ts";
import type { ClosedEntry } from "./tech-debt-ledger.ts";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

export const BASELINE_PATH = "tests/ci-ratchet.toml";
const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm;

export function git(root: string, args: readonly string[]): string {
  return execFileSync("git", args, { cwd: root, encoding: "utf8" });
}

interface LineRange {
  readonly start: number;
  readonly length: number;
}

function includes(range: LineRange, line: number): boolean {
  return line >= range.start && line < range.start + range.length;
}

function evidenceLocation(value: string): { path: string; line: number; side: "base" | "candidate" } {
  const deletion = value.startsWith("base:");
  const reference = deletion ? value.slice("base:".length) : value;
  const separator = reference.lastIndexOf(":");
  const path = reference.slice(0, separator);
  const line = Number(reference.slice(separator + 1));
  if (!Number.isSafeInteger(line) || line < 1 || path.split("/").some((part) => ["", ".", "..", ".git"].includes(part))) {
    throw new DebtValidationError(`Invalid evidence location ${value}`);
  }
  if (path === LEDGER_PATH || path === BASELINE_PATH) {
    throw new DebtValidationError(`Debt credit requires source or policy evidence for ${value}`);
  }
  return { path, line, side: deletion ? "base" : "candidate" };
}

function locationsIn(value: MetricValue | undefined, path: string): readonly Offender[] {
  return value?.offenders.filter((offender) => offender.path === path) ?? [];
}

interface Hunk {
  readonly before: LineRange;
  readonly after: LineRange;
}

type Location = ReturnType<typeof evidenceLocation>;

function claim(hunk: Hunk, location: Location, before: readonly Offender[], after: readonly Offender[], ceiling: boolean): string | undefined {
  const removed = before.filter(({ line }) => line !== undefined && includes(hunk.before, line));
  const added = after.filter(({ line }) => line !== undefined && includes(hunk.after, line));
  if (before.some(({ line }) => line === undefined)) {
    return ceiling && after.length === 0 && hunk.before.length > hunk.after.length ? "" : undefined;
  }
  if (!ceiling) {
    return location.side === "candidate" && added.length > removed.length
      && added.some(({ line }) => line === location.line) ? "" : undefined;
  }
  if (location.side === "candidate" && (hunk.before.length !== 1 || hunk.after.length !== 1)) {
    return undefined;
  }
  const oldLine = location.side === "base" ? location.line : hunk.before.start + location.line - hunk.after.start;
  const offender = removed.find(({ line }) => line === oldLine);
  if (!offender || added.some(({ line, subject }) => line === hunk.after.start + oldLine - hunk.before.start
      && subject === offender.subject)) {
    return undefined;
  }
  const subject = offender.subject;
  const sameSubject = (item: Offender): boolean => item.subject === subject;
  return removed.filter(sameSubject).length > added.filter(sameSubject).length ? subject ?? "" : undefined;
}

function matchingClaim(patch: string, location: Location, before: readonly Offender[], after: readonly Offender[], ceiling: boolean): string | undefined {
  for (const hunk of patch.matchAll(HUNK)) {
    const ranges = {
      before: { start: Number(hunk[1]), length: Number(hunk[2] ?? 1) },
      after: { start: Number(hunk[3]), length: Number(hunk[4] ?? 1) },
    };
    if (includes(location.side === "base" ? ranges.before : ranges.after, location.line)) {
      return claim(ranges, location, before, after, ceiling);
    }
  }
  return undefined;
}

export interface EvidenceComparison {
  readonly base: string;
  readonly candidate: string;
  readonly before: RepositorySnapshot;
  readonly after: RepositorySnapshot;
  readonly oldMetrics: ReadonlyMap<string, MetricValue>;
  readonly newMetrics: ReadonlyMap<string, MetricValue>;
}

export function verifyEvidence(comparison: EvidenceComparison, entries: readonly ClosedEntry[]): void {
  const locations = new Set<string>();
  const pathCredits = new Map<string, number>();
  for (const entry of entries) {
    const location = evidenceLocation(entry.evidence);
    const { path, line, side } = location;
    if (locations.has(entry.evidence)) {
      throw new DebtValidationError(`Debt credit requires a separate evidence location for ${entry.id}`);
    }
    locations.add(entry.evidence);
    const tree = side === "base" ? comparison.before : comparison.after;
    if (!tree.has(path) || tree.isBinary(path) || tree.lineCount(path) < line) {
      throw new DebtValidationError(`${entry.id} evidence does not exist at ${entry.evidence}`);
    }
    const patch = git(tree.root, [
      "--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
      "--unified=0", comparison.base, comparison.candidate, "--", path,
    ]);
    const before = locationsIn(comparison.oldMetrics.get(entry.metric), path);
    const after = locationsIn(comparison.newMetrics.get(entry.metric), path);
    const ceiling = entry.before > entry.after;
    const subject = matchingClaim(patch, location, before, after, ceiling);
    const units = pathImprovement(before, after, subject, ceiling);
    const group = evidenceGroup(entry.metric, subject);
    const key = `${path}:${group}`;
    const credit = pathCredits.get(key) ?? 0;
    if (subject === undefined || units <= credit || (entry.metric === "duplicate_crate_names" && after.some((item) => item.subject === subject))) {
      throw new DebtValidationError(`${entry.id} evidence must cite a changed line linked to ${entry.metric} at ${entry.evidence}`);
    }
    pathCredits.set(key, credit + 1);
  }
}

function pathImprovement(before: readonly Offender[], after: readonly Offender[], subject: string | undefined, ceiling: boolean): number {
  if (subject) {
    const extras = (items: readonly Offender[]): number => Math.max(0, items.filter((item) => item.subject === subject).length - 1);
    return extras(before) - extras(after);
  }
  return ceiling ? before.length - after.length : after.length - before.length;
}

function evidenceGroup(metric: string, subject: string | undefined): string {
  if (subject) {
    return `duplicate:${subject}`;
  }
  return metric.startsWith("files_") ? "file_length" : metric;
}
