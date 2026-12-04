// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { appendFileSync } from "node:fs";
import { computeMetrics } from "./ratchet-metrics.ts";
import { verifyEvidence } from "./tech-debt-evidence.ts";
import { compareUtf16, RepositorySnapshot } from "./ratchet-snapshot.ts";
import { adjacentWeek, isoWeek, LEDGER_PATH, parseLedger } from "./tech-debt-ledger.ts";
import type { Ledger, OpenEntry } from "./tech-debt-ledger.ts";
import { audit, pullRequestChanges, validateRatchetCredit } from "./tech-debt-policy.ts";
import type { PullRequest } from "./tech-debt-policy.ts";

const NODE_ARGUMENTS = 2;
const SELECTION_SIZE = 3;

function publish(lines: readonly string[]): void {
  const text = `${lines.join("\n")}\n`;
  process.stdout.write(text);
  const summary = process.env.GITHUB_STEP_SUMMARY;
  if (summary) {
    appendFileSync(summary, text);
  }
}

function report(result: ReturnType<typeof audit>): void {
  const status = result.paused ? "Paused" : result.enforced ? "Enforced" : "Reporting only";
  const lines = [
    `## Weekly debt audit for ${result.week}`,
    "",
    `**${status}**`,
    "",
    `- Verified closures: ${String(result.closures.length)}`,
    `- Net verified units: ${String(result.closures.length)}`,
    `- Quota: ${String(result.quota)} including ${String(result.carryOver)} hotfix deferrals`,
    `- Missing: ${String(result.missing)}`,
  ];
  publish(lines);
}

function readLedger(snapshot: RepositorySnapshot): Ledger {
  if (!snapshot.has(LEDGER_PATH)) {
    throw new Error(`Missing tracked ${LEDGER_PATH}`);
  }
  return parseLedger(snapshot.readText(LEDGER_PATH));
}

export function checkPullRequest(root: string, base: string, candidate: string, pr: PullRequest): boolean {
  const before = new RepositorySnapshot(root, base);
  const after = new RepositorySnapshot(root, candidate);
  const change = pullRequestChanges(readLedger(before), readLedger(after), pr);
  if (change.closures.length > 0) {
    const oldMetrics = computeMetrics(before);
    const newMetrics = computeMetrics(after);
    validateRatchetCredit(change.closures, oldMetrics, newMetrics);
    verifyEvidence({ base, candidate, before, after, oldMetrics, newMetrics }, change.closures);
    publish(change.closures.map(({ id, evidence }) => `- ${id} verified at ${evidence}`));
  }
  // Merged closures were verified against their original base and candidate.
  // The immutable ledger retains the proof without pinning current source lines.
  report(change.result);
  if (change.exemption) {
    publish([`PR #${String(pr.number)} has a ${change.exemption.label} exemption for ${pr.currentWeek}.`]);
    return true;
  }
  return !change.result.enforced || change.result.missing === 0;
}

function select(ledger: Ledger): void {
  const entries = ledger.entries.filter((entry): entry is OpenEntry => entry.status === "open");
  const ordered = entries.sort((left, right) => right.severity - left.severity
    || left.effort - right.effort || compareUtf16(left.id, right.id));
  for (const { id, issue, metric } of ordered.slice(0, SELECTION_SIZE)) {
    process.stdout.write(`${id} ${issue} ${metric}\n`);
  }
}

export function run(command: string, root: string, time: Date): number {
  const snapshot = new RepositorySnapshot(root);
  if (!snapshot.has(LEDGER_PATH)) {
    throw new Error(`Missing tracked ${LEDGER_PATH}`);
  }
  const ledger = parseLedger(snapshot.readText(LEDGER_PATH));
  const currentWeek = isoWeek(time);
  if (command === "audit-week") {
    const result = audit(ledger, adjacentWeek(currentWeek, "previous"));
    report(result);
    return result.enforced && result.missing > 0 ? 1 : 0;
  }
  if (command === "validate") {
    return 0;
  }
  if (command === "select") {
    select(ledger);
    return 0;
  }
  throw new Error("Usage: node scripts/tech-debt.ts <audit-week|validate|select>");
}

if (import.meta.main) {
  try {
    const [command = ""] = process.argv.slice(NODE_ARGUMENTS);
    process.exitCode = run(command, process.cwd(), new Date());
  } catch (error) {
    process.stderr.write(`tech-debt: ${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = 1;
  }
}
