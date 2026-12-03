// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { LEDGER_PATH } from "./tech-debt-ledger.ts";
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
    throw new Error(`Invalid evidence location ${value}`);
  }
  if (path === LEDGER_PATH || path === BASELINE_PATH) {
    throw new Error(`Debt credit requires source or policy evidence for ${value}`);
  }
  return { path, line, side: deletion ? "base" : "candidate" };
}

function touches(offenders: readonly Offender[], path: string, range: LineRange): boolean {
  return offenders.some((offender) => offender.path === path
    && (offender.line === undefined ? range.length > 0 : includes(range, offender.line)));
}

function countAtPath(value: MetricValue | undefined, path: string): number {
  return value?.offenders.filter((offender) => offender.path === path).length ?? 0;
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
    const { path, line, side } = evidenceLocation(entry.evidence);
    if (locations.has(entry.evidence)) {
      throw new Error(`Debt credit requires a separate evidence location for ${entry.id}`);
    }
    locations.add(entry.evidence);
    const tree = side === "base" ? comparison.before : comparison.after;
    if (!tree.has(path) || tree.isBinary(path) || tree.lineCount(path) < line) {
      throw new Error(`${entry.id} evidence does not exist at ${entry.evidence}`);
    }
    const patch = git(tree.root, [
      "--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
      "--unified=0", comparison.base, comparison.candidate, "--", path,
    ]);
    const metric = comparison.oldMetrics.get(entry.metric);
    const current = comparison.newMetrics.get(entry.metric);
    const pathBefore = countAtPath(metric, path);
    const pathAfter = countAtPath(current, path);
    const pathImprovement = entry.before > entry.after ? pathBefore - pathAfter : pathAfter - pathBefore;
    const metricGroup = entry.metric.startsWith("files_") ? "file_length" : entry.metric;
    const key = `${path}:${metricGroup}`;
    const credit = pathCredits.get(key) ?? 0;
    const linked = [...patch.matchAll(HUNK)].some((hunk) => {
      const before = { start: Number(hunk[1]), length: Number(hunk[2] ?? 1) };
      const after = { start: Number(hunk[3]), length: Number(hunk[4] ?? 1) };
      return pathImprovement > credit && includes(side === "base" ? before : after, line)
        && (touches(metric?.offenders ?? [], path, before) || touches(current?.offenders ?? [], path, after));
    });
    if (!linked) {
      throw new Error(`${entry.id} evidence must cite a changed line linked to ${entry.metric} at ${entry.evidence}`);
    }
    pathCredits.set(key, credit + 1);
  }
}
