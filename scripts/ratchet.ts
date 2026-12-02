// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Monotonic debt ratchet.
//
// Ceilings must not grow and floors must not shrink. Improvements are also
// failures: the baseline is only meaningful when it is tightened in the same
// change, so `ratchet:check` never lets a stale number linger.

import { execFileSync } from "node:child_process";
import { appendFileSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { isBaselineCurrent, parseBaseline, rewriteBaseline } from "./ratchet-baseline.ts";
import type { Baseline } from "./ratchet-baseline.ts";
import { formatDelta, formatOffender } from "./ratchet-format.ts";
import {
  COUNTER_VERSION,
  COVERAGE_METRICS,
  COVERAGE_RULE,
  METRIC_DEFINITIONS,
  SCHEMA_VERSION,
  computeMetrics,
  isFloorMetric,
} from "./ratchet-metrics.ts";
import { RepositorySnapshot } from "./ratchet-snapshot.ts";
import type { Offender } from "./ratchet-types.ts";

const BASELINE_PATH = "tests/ci-ratchet.toml";
const SUMMARY_ENV = "GITHUB_STEP_SUMMARY";
const EXIT_OK = 0;
const EXIT_FAILURE = 1;
const EXIT_USAGE = 2;
const JSON_INDENT = 2;
const NODE_ARGUMENT_OFFSET = 2;
const NO_ACTUAL = "unmeasured";

type MetricStatus = "pass" | "regression" | "improvement" | "unmeasured";

interface MetricResult {
  readonly metric: string;
  readonly baseline: number;
  readonly actual: number | null;
  readonly delta: number | null;
  readonly status: MetricStatus;
  readonly offenders: readonly Offender[];
}

interface CheckOptions {
  readonly json: boolean;
  readonly explain: boolean;
}

interface UpdateOptions {
  readonly dryRun: boolean;
  readonly allowDebt: boolean;
}

class UsageError extends Error {}

function usage(): string {
  return [
    "Usage:",
    "  node scripts/ratchet.ts check [--json] [--explain]",
    "  node scripts/ratchet.ts update [--dry-run] [--allow-debt]",
    "",
  ].join("\n");
}

function parseCheckOptions(args: readonly string[]): CheckOptions {
  let json = false;
  let explain = false;
  for (const arg of args) {
    if (arg === "--json") {
      json = true;
    } else if (arg === "--explain") {
      explain = true;
    } else {
      throw new UsageError(`unknown check option: ${arg}`);
    }
  }
  if (json && explain) {
    throw new UsageError("--json and --explain cannot be combined");
  }
  return { json, explain };
}

function parseUpdateOptions(args: readonly string[]): UpdateOptions {
  let dryRun = false;
  let allowDebt = false;
  for (const arg of args) {
    if (arg === "--dry-run") {
      dryRun = true;
    } else if (arg === "--allow-debt") {
      allowDebt = true;
    } else {
      throw new UsageError(`unknown update option: ${arg}`);
    }
  }
  return { dryRun, allowDebt };
}

function validateSchemaVersion(baseline: Baseline): void {
  if (baseline.schemaVersion !== SCHEMA_VERSION) {
    throw new Error(
      `${BASELINE_PATH}: schema_version is ${String(baseline.schemaVersion)}, expected ${String(SCHEMA_VERSION)}`,
    );
  }
}

function validateCounterVersion(baseline: Baseline): void {
  if (baseline.counterVersion !== COUNTER_VERSION) {
    throw new Error(
      `${BASELINE_PATH}: counter_version is ${String(baseline.counterVersion)}, expected ${String(COUNTER_VERSION)}; run \`pnpm ratchet:update\``,
    );
  }
}

function validateMetricKeys(baseline: Baseline): void {
  for (const definition of METRIC_DEFINITIONS) {
    if (!baseline.numbers.has(definition.name)) {
      throw new Error(`metric ${definition.name} is missing from ${BASELINE_PATH}`);
    }
  }
  for (const metric of COVERAGE_METRICS) {
    if (!baseline.numbers.has(metric)) {
      throw new Error(`coverage metric ${metric} is missing from ${BASELINE_PATH}`);
    }
  }
}

function classify(
  direction: "ceiling" | "floor",
  baseline: number,
  actual: number,
): MetricStatus {
  if (actual === baseline) {
    return "pass";
  }
  const growth = direction === "ceiling" ? actual > baseline : actual < baseline;
  return growth ? "regression" : "improvement";
}

function evaluate(snapshot: RepositorySnapshot): MetricResult[] {
  const baseline = parseBaseline(snapshot.readText(BASELINE_PATH));
  validateSchemaVersion(baseline);
  validateCounterVersion(baseline);
  validateMetricKeys(baseline);
  const metrics = computeMetrics(snapshot);
  const rows: MetricResult[] = [];
  for (const definition of METRIC_DEFINITIONS) {
    const base = baseline.numbers.get(definition.name);
    const measured = metrics.get(definition.name);
    if (base === undefined || measured === undefined) {
      throw new Error(`metric ${definition.name} is missing from ${BASELINE_PATH}`);
    }
    rows.push({
      metric: definition.name,
      baseline: base,
      actual: measured.actual,
      delta: measured.actual - base,
      status: classify(definition.direction, base, measured.actual),
      offenders: measured.offenders,
    });
  }
  for (const metric of COVERAGE_METRICS) {
    const base = baseline.numbers.get(metric);
    if (base === undefined) {
      throw new Error(`coverage metric ${metric} is missing from ${BASELINE_PATH}`);
    }
    rows.push({
      metric,
      baseline: base,
      actual: null,
      delta: null,
      status: "unmeasured",
      offenders: [],
    });
  }
  return rows;
}

function formatTable(rows: readonly MetricResult[]): string {
  const lines = [
    "| Metric | Baseline | Actual | Delta | Status |",
    "| --- | ---: | ---: | ---: | --- |",
  ];
  for (const row of rows) {
    const actual = row.actual === null ? NO_ACTUAL : String(row.actual);
    lines.push(
      `| ${row.metric} | ${String(row.baseline)} | ${actual} | ${formatDelta(row.delta)} | ${row.status} |`,
    );
  }
  return lines.join("\n");
}

function failureText(rows: readonly MetricResult[]): string {
  const lines: string[] = [];
  for (const row of rows) {
    if (row.status !== "regression" && row.status !== "improvement") {
      continue;
    }
    lines.push(
      `FAIL ${row.metric}: baseline ${String(row.baseline)}, actual ${String(row.actual)}`,
    );
    if (row.status === "improvement") {
      lines.push(
        "The baseline can be tightened. Run `pnpm ratchet:update` and commit the result.",
      );
      continue;
    }
    if (isFloorMetric(row.metric)) {
      lines.push("Restore the missing tests or get owner approval to lower the floor.");
      continue;
    }
    if (row.offenders.length === 0) {
      lines.push("Reduce the debt or get owner approval to raise the baseline.");
      continue;
    }
    lines.push("Current occurrences:");
    for (const offender of row.offenders) {
      lines.push(`  ${formatOffender(offender)}`);
    }
    lines.push("Reduce the debt or get owner approval to raise the baseline.");
  }
  return lines.join("\n");
}

function explainText(): string {
  const lines = ["## Ratchet metric rules", ""];
  for (const definition of METRIC_DEFINITIONS) {
    lines.push(
      `- \`${definition.name}\` (${definition.direction}): ${definition.rule}`,
    );
  }
  for (const metric of COVERAGE_METRICS) {
    lines.push(`- \`${metric}\` (coverage): ${COVERAGE_RULE}`);
  }
  return lines.join("\n");
}

function jsonRows(rows: readonly MetricResult[]): readonly unknown[] {
  return rows.map((row) => ({
    metric: row.metric,
    baseline: row.baseline,
    actual: row.actual,
    delta: row.delta,
    status: row.status,
  }));
}

function appendSummary(table: string, failures: string): void {
  const summary = process.env[SUMMARY_ENV];
  if (summary === undefined || summary === "") {
    return;
  }
  const text = failures === "" ? `${table}\n` : `${table}\n\n${failures}\n`;
  appendFileSync(summary, text);
}

function check(root: string, options: CheckOptions): number {
  const snapshot = new RepositorySnapshot(root);
  const rows = evaluate(snapshot);
  const table = formatTable(rows);
  const failures = failureText(rows);
  if (options.explain) {
    process.stdout.write(`${explainText()}\n\n`);
  }
  if (options.json) {
    process.stdout.write(
      `${JSON.stringify(jsonRows(rows), null, JSON_INDENT)}\n`,
    );
  } else {
    process.stdout.write(`${table}\n`);
  }
  appendSummary(table, failures);
  if (failures === "") {
    return EXIT_OK;
  }
  process.stderr.write(`${failures}\n`);
  return EXIT_FAILURE;
}

function gitHead(root: string): string {
  const revision = execFileSync("git", ["rev-parse", "HEAD"], {
    cwd: root,
    encoding: "utf8",
  }).trim();
  return revision === "" ? "unknown" : revision;
}

function writeBaseline(snapshot: RepositorySnapshot, original: string, text: string): void {
  const path = join(snapshot.root, BASELINE_PATH);
  const staging = mkdtempSync(join(dirname(path), ".ratchet-"));
  try {
    const candidate = join(staging, "baseline.toml");
    writeFileSync(candidate, text);
    const current = new RepositorySnapshot(snapshot.root).readText(BASELINE_PATH);
    if (current !== original) {
      throw new Error(`${BASELINE_PATH} changed during update; rerun the command`);
    }
    renameSync(candidate, path);
  } finally {
    rmSync(staging, { recursive: true });
  }
}

function update(root: string, options: UpdateOptions): number {
  const snapshot = new RepositorySnapshot(root);
  const text = snapshot.readText(BASELINE_PATH);
  const baseline = parseBaseline(text);
  validateSchemaVersion(baseline);
  validateMetricKeys(baseline);
  const metrics = computeMetrics(snapshot);
  const values = new Map(
    [...metrics].map(([name, value]) => [name, value.actual]),
  );
  if (isBaselineCurrent(baseline, values)) {
    process.stdout.write("Baseline is already current.\n");
    return EXIT_OK;
  }
  const worsening = METRIC_DEFINITIONS.filter((definition) => {
    const base = baseline.numbers.get(definition.name);
    const next = values.get(definition.name);
    if (base === undefined || next === undefined) {
      return false;
    }
    return definition.direction === "ceiling" ? next > base : next < base;
  });
  if (worsening.length > 0 && !options.allowDebt) {
    const names = worsening.map((definition) => definition.name).join(", ");
    throw new Error(
      `refusing to accept more debt in ${names}; reduce the debt or rerun with \`pnpm ratchet:update --allow-debt\` after owner approval`,
    );
  }
  for (const definition of worsening) {
    process.stderr.write(
      `WARNING: accepting more debt for ${definition.name}\n`,
    );
  }
  const rewrite = rewriteBaseline(
    text,
    values,
    gitHead(root),
    COUNTER_VERSION,
  );
  for (const change of rewrite.changes) {
    process.stdout.write(`${change.key}: ${change.before} -> ${change.after}\n`);
  }
  if (rewrite.changes.length === 0) {
    process.stdout.write("Baseline is already current.\n");
  }
  if (options.dryRun) {
    process.stdout.write(
      `Dry run: ${BASELINE_PATH} was not written.\n`,
    );
    return EXIT_OK;
  }
  writeBaseline(snapshot, text, rewrite.text);
  process.stdout.write(
    `Updated ${BASELINE_PATH}. Commit the result.\n`,
  );
  return EXIT_OK;
}

/// Run one ratchet command; exported for tests.
export function runRatchet(argv: readonly string[], root: string): number {
  const [command, ...args] = argv;
  try {
    if (command === "check") {
      return check(root, parseCheckOptions(args));
    }
    if (command === "update") {
      return update(root, parseUpdateOptions(args));
    }
    process.stderr.write(usage());
    return EXIT_USAGE;
  } catch (error) {
    if (error instanceof UsageError) {
      process.stderr.write(`ratchet: ${error.message}\n${usage()}`);
      return EXIT_USAGE;
    }
    const message = error instanceof Error ? error.message : String(error);
    process.stderr.write(`ratchet: ${message}\n`);
    return EXIT_FAILURE;
  }
}

if (import.meta.main) {
  process.exit(
    runRatchet(process.argv.slice(NODE_ARGUMENT_OFFSET), process.cwd()),
  );
}
