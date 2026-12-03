// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { countLines } from "./check-file-length.ts";
import { parseBaseline } from "./ratchet-baseline.ts";
import { compareUtf16, RepositorySnapshot } from "./ratchet-snapshot.ts";
import { adjacentWeek, isoWeek, LEDGER_PATH, parseLedger } from "./tech-debt-ledger.ts";
import type { ClosedEntry, Ledger, OpenEntry } from "./tech-debt-ledger.ts";
import { audit, pullRequestChanges, validateRatchetCredit } from "./tech-debt-policy.ts";

const BASELINE_PATH = "tests/ci-ratchet.toml";
const NODE_ARGUMENTS = 2;
const REVISION = /^[a-f\d]{40}$/;
const HUNK = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@/gm;
const SELECTION_SIZE = 3;

function git(root: string, args: readonly string[]): string {
  return execFileSync("git", args, { cwd: root, encoding: "utf8" });
}

function evidenceLocation(evidence: string): { path: string; line: number } {
  const separator = evidence.lastIndexOf(":");
  const path = evidence.slice(0, separator);
  const line = Number(evidence.slice(separator + 1));
  const segment = path.split("/");
  if (!Number.isSafeInteger(line) || segment.some((part) => ["", ".", "..", ".git"].includes(part))) {
    throw new Error(`Invalid evidence location ${evidence}`);
  }
  if (path === LEDGER_PATH || path === BASELINE_PATH) {
    throw new Error(`Debt credit requires source or policy evidence for ${evidence}`);
  }
  return { path, line };
}

function verifyEvidence(snapshot: RepositorySnapshot, closures: readonly ClosedEntry[], base?: string): void {
  const locations = new Set<string>();
  for (const entry of closures) {
    const { path, line } = evidenceLocation(entry.evidence);
    if (!snapshot.has(path) || snapshot.isBinary(path) || countLines(snapshot.readText(path)) < line) {
      throw new Error(`${entry.id} evidence does not exist in the tracked tree at ${entry.evidence}`);
    }
    if (locations.has(entry.evidence)) {
      throw new Error(`Debt credit requires a separate evidence location for ${entry.id}`);
    }
    locations.add(entry.evidence);
    if (base === undefined) {
      continue;
    }
    const patch = git(snapshot.root, [
      "--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
      "--unified=0", base, "HEAD", "--", path,
    ]);
    const changed = [...patch.matchAll(HUNK)].some((range) => {
      const start = Number(range[1]);
      return line >= start && line < start + Number(range[2] ?? 1);
    });
    if (!changed) {
      throw new Error(`${entry.id} evidence must be on a changed line at ${entry.evidence}`);
    }
  }
}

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

function readBaseLedger(root: string, base: string, candidate: Ledger): Ledger {
  if (git(root, ["ls-tree", "--name-only", base, "--", LEDGER_PATH]).trim() === "") {
    if (candidate.entries.length || candidate.pauses.length || candidate.exemptions.length) {
      throw new Error("The first ledger commit must start with an empty ledger");
    }
    return candidate;
  }
  return parseLedger(git(root, ["show", `${base}:${LEDGER_PATH}`]));
}

function checkPullRequest(snapshot: RepositorySnapshot, ledger: Ledger, currentWeek: string): number {
  const base = process.env.DEBT_BASE_SHA ?? "";
  const author = process.env.DEBT_PR_AUTHOR?.toLowerCase() ?? "";
  const number = Number(process.env.DEBT_PR_NUMBER);
  const suppliedLabels: unknown = JSON.parse(process.env.DEBT_PR_LABELS ?? "[]");
  if (!Array.isArray(suppliedLabels) || !suppliedLabels.every((label): label is string => typeof label === "string")) {
    throw new Error("DEBT_PR_LABELS must be an array of label names");
  }
  if (!REVISION.test(base) || git(snapshot.root, ["rev-parse", "HEAD^1"]).trim() !== base
      || !Number.isSafeInteger(number) || number < 1 || !author) {
    throw new Error("check-pr requires a pull request merge tree and its base SHA, number and author");
  }
  const original = readBaseLedger(snapshot.root, base, ledger);
  const change = pullRequestChanges(original, ledger, { number, author, labels: suppliedLabels, currentWeek });
  verifyEvidence(snapshot, change.closures, base);
  if (change.result.enforced) {
    verifyEvidence(snapshot, change.result.closures);
  }
  if (change.closures.length > 0) {
    const before = parseBaseline(git(snapshot.root, ["show", `${base}:${BASELINE_PATH}`]));
    const after = parseBaseline(snapshot.readText(BASELINE_PATH));
    validateRatchetCredit(change.closures, before, after);
    publish(change.closures.map(({ id, evidence }) => `- ${id} verified at ${evidence}`));
  }
  report(change.result);
  if (change.exemption) {
    publish([`PR #${String(number)} has a ${change.exemption.label} exemption for ${currentWeek}.`]);
    return 0;
  }
  return change.result.enforced && change.result.missing > 0 ? 1 : 0;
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
  if (command === "check-pr") {
    return checkPullRequest(snapshot, ledger, currentWeek);
  }
  if (command === "audit-week") {
    const result = audit(ledger, adjacentWeek(currentWeek, "previous"));
    verifyEvidence(snapshot, result.closures);
    report(result);
    return result.enforced && result.missing > 0 ? 1 : 0;
  }
  if (command === "validate") {
    verifyEvidence(snapshot, ledger.entries.filter((entry) => entry.status === "closed"));
    return 0;
  }
  if (command === "select") {
    select(ledger);
    return 0;
  }
  throw new Error("Usage: node scripts/tech-debt.ts <check-pr|audit-week|validate|select>");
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
