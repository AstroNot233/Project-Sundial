// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { readFileSync, rmSync, symlinkSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

import {
  baseFiles,
  createRepository,
  readFixture,
  removeRepository,
  runRatchet,
  updatedRepository,
  writeFixture,
} from "./ratchet-fixtures.ts";
import {
  COUNTER_VERSION,
  COVERAGE_METRICS,
  METRIC_DEFINITIONS,
} from "./ratchet-metrics.ts";

const UNWRAP = ".unwrap()";
const BASELINE = "tests/ci-ratchet.toml";
const SOURCE = "apps/example/src/lib.rs";
const TWO_UNWRAPS = 2;

void test("the ratchet refuses a symlinked baseline", (context) => {
  const root = createRepository({ ...baseFiles(), [SOURCE]: sourceWithUnwraps(1) });
  const target = "tests/baseline-target.toml";
  try {
    const original = readFixture(root, BASELINE);
    writeFixture(root, target, original);
    rmSync(join(root, BASELINE));
    try {
      symlinkSync(join(root, target), join(root, BASELINE), "file");
    } catch (error) {
      context.skip(`symlinks unavailable: ${String(error)}`);
      return;
    }
    for (const options of [["check"], ["update", "--allow-debt"]]) {
      const result = runRatchet(root, options);
      assert.equal(result.status, 1);
      assert.match(result.stderr, /refusing to read non-regular file tests\/ci-ratchet\.toml/);
    }
    assert.equal(readFixture(root, target), original);
  } finally {
    removeRepository(root);
  }
});

function sourceWithUnwraps(count: number): string {
  const lines = ["pub fn example() {"];
  for (let index = 0; index < count; index += 1) {
    lines.push(`    value${String(index)}${UNWRAP};`);
  }
  lines.push("}");
  return `${lines.join("\n")}\n`;
}

function withUpdatedRepository(
  files: Readonly<Record<string, string>>,
  run: (root: string) => void,
): void {
  const root = updatedRepository(files);
  try {
    run(root);
  } finally {
    removeRepository(root);
  }
}

void test("ceiling passes when the actual value matches the baseline", () => {
  withUpdatedRepository({ [SOURCE]: sourceWithUnwraps(1) }, (root) => {
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(
      result.stdout,
      /\| prod_unwrap \| 1 \| 1 \| 0 \| pass \|/,
    );
  });
});

void test("ceiling regression names the offending path and line", () => {
  withUpdatedRepository({ [SOURCE]: sourceWithUnwraps(1) }, (root) => {
    writeFixture(root, SOURCE, sourceWithUnwraps(TWO_UNWRAPS));
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /prod_unwrap: baseline 1, actual 2/);
    assert.match(result.stderr, /apps\/example\/src\/lib\.rs:3/);
  });
});

void test("ceiling improvement fails until the baseline is tightened", () => {
  withUpdatedRepository({ [SOURCE]: sourceWithUnwraps(TWO_UNWRAPS) }, (root) => {
    writeFixture(root, SOURCE, sourceWithUnwraps(1));
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /prod_unwrap: baseline 2, actual 1/);
    assert.match(result.stderr, /pnpm ratchet:update/);
  });
});

const POLICY_TEST_FILE = "tests/tests/sample.rs";
const POLICY_ONE_TEST = "#[test]\nfn first() {}\n";
const POLICY_TWO_TESTS = `${POLICY_ONE_TEST}#[test]\nfn second() {}\n`;

void test("floor passes when the actual value matches the baseline", () => {
  withUpdatedRepository({ [POLICY_TEST_FILE]: POLICY_ONE_TEST }, (root) => {
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(
      result.stdout,
      /\| rust_test_count \| 1 \| 1 \| 0 \| pass \|/,
    );
  });
});

void test("floor regression fails when a test disappears", () => {
  withUpdatedRepository({ [POLICY_TEST_FILE]: POLICY_ONE_TEST }, (root) => {
    writeFixture(root, POLICY_TEST_FILE, "");
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /rust_test_count: baseline 1, actual 0/);
    assert.match(result.stderr, /Restore the missing tests/);
    assert.doesNotMatch(result.stderr, /Current occurrences:/);
  });
});

void test("floor improvement fails until the baseline is tightened", () => {
  withUpdatedRepository({ [POLICY_TEST_FILE]: POLICY_ONE_TEST }, (root) => {
    writeFixture(root, POLICY_TEST_FILE, POLICY_TWO_TESTS);
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /rust_test_count: baseline 1, actual 2/);
    assert.match(result.stderr, /pnpm ratchet:update/);
  });
});

void test("unmeasured coverage is reported without failing", () => {
  withUpdatedRepository({}, (root) => {
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /coverage_overall \| 0 \| unmeasured \| — \| unmeasured/);
  });
});

void test("update rewrites numbers and preserves the manifest shape", () => {
  const root = createRepository({
    ...baseFiles(),
    [SOURCE]: sourceWithUnwraps(1),
  });
  try {
    const before = readFixture(root, BASELINE);
    const result = runRatchet(root, ["update", "--allow-debt"]);
    assert.equal(result.status, 0, result.stderr);
    const after = readFixture(root, BASELINE);
    assert.ok(
      after.startsWith("# SPDX" + "-FileCopyrightText: 2026 Axolotl Team"),
    );
    assert.ok(after.includes("# Keep this comment: update must preserve comments and key order."));
    assert.ok(after.includes("prod_unwrap = 1"));
    assert.notEqual(before, after);
    const keys = ["allow_expect_total", "prod_unwrap", "node_test_count", "coverage_overall"];
    const positions = keys.map((key) => after.indexOf(`${key} =`));
    assert.deepEqual(positions, [...positions].sort((left, right) => left - right));
    assert.equal(after.includes('measured_at = "0000000000000000000000000000000000000000"'), false);
  } finally {
    removeRepository(root);
  }
});

void test("update --dry-run previews changes without writing", () => {
  const root = createRepository({
    ...baseFiles(),
    [SOURCE]: sourceWithUnwraps(1),
  });
  try {
    const before = readFixture(root, BASELINE);
    const result = runRatchet(root, ["update", "--dry-run", "--allow-debt"]);
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFixture(root, BASELINE), before);
    assert.match(result.stdout, /prod_unwrap: 0 -> 1/);
    assert.match(result.stdout, /Dry run/);
  } finally {
    removeRepository(root);
  }
});

void test("update rejects a baseline missing a coverage key", () => {
  const root = createRepository({
    ...baseFiles(),
    [SOURCE]: sourceWithUnwraps(1),
  });
  try {
    const malformed = readFixture(root, BASELINE).replace(
      "coverage_overall = 0\n",
      "",
    );
    writeFixture(root, BASELINE, malformed);
    const result = runRatchet(root, ["update", "--allow-debt"]);
    assert.equal(result.status, 1);
    assert.match(
      result.stderr,
      /coverage metric coverage_overall is missing/,
    );
    assert.equal(readFixture(root, BASELINE), malformed);
  } finally {
    removeRepository(root);
  }
});

void test("update upgrades a counter-version baseline", () => {
  const root = createRepository({
    ...baseFiles(),
    [SOURCE]: sourceWithUnwraps(1),
  });
  try {
    const stale = readFixture(root, BASELINE).replace(
      `counter_version = ${String(COUNTER_VERSION)}`,
      `counter_version = ${String(COUNTER_VERSION - 1)}`,
    );
    writeFixture(root, BASELINE, stale);
    const result = runRatchet(root, ["update", "--allow-debt"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(
      readFixture(root, BASELINE),
      new RegExp(`counter_version = ${String(COUNTER_VERSION)}\\b`),
    );
  } finally {
    removeRepository(root);
  }
});

void test("check and update reject unknown baseline metrics", () => {
  const root = createRepository(baseFiles());
  try {
    const text = `${readFixture(root, BASELINE)}unknown_metric = 0\n`;
    writeFixture(root, BASELINE, text);
    for (const command of ["check", "update"]) {
      const result = runRatchet(root, [command]);
      assert.equal(result.status, 1);
      assert.match(result.stderr, /tests\/ci-ratchet\.toml:\d+: unknown metric unknown_metric/);
    }
    assert.equal(readFixture(root, BASELINE), text);
  } finally {
    removeRepository(root);
  }
});

void test("update leaves a current baseline untouched", () => {
  const root = updatedRepository();
  try {
    const stale = readFixture(root, BASELINE).replace(
      /measured_at = "[^"]+"/,
      'measured_at = "previous"',
    );
    writeFixture(root, BASELINE, stale);
    const result = runRatchet(root, ["update"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Baseline is already current/);
    assert.equal(readFixture(root, BASELINE), stale);
  } finally {
    removeRepository(root);
  }
});

void test("update refuses to accept more debt without an explicit approval", () => {
  const root = updatedRepository({ [SOURCE]: sourceWithUnwraps(1) });
  try {
    writeFixture(root, SOURCE, sourceWithUnwraps(TWO_UNWRAPS));
    const before = readFixture(root, BASELINE);
    const refused = runRatchet(root, ["update"]);
    assert.equal(refused.status, 1);
    assert.match(refused.stderr, /refusing to accept more debt/);
    assert.equal(readFixture(root, BASELINE), before);
    const allowed = runRatchet(root, ["update", "--allow-debt"]);
    assert.equal(allowed.status, 0, allowed.stderr);
    assert.match(allowed.stderr, /WARNING: accepting more debt/);
    assert.match(readFixture(root, BASELINE), /prod_unwrap = 2/);
  } finally {
    removeRepository(root);
  }
});

interface JsonRow {
  readonly metric: string;
  readonly baseline: number;
  readonly actual: number | null;
  readonly delta: number | null;
  readonly status: string;
}

void test("--json returns the documented machine-readable array", () => {
  withUpdatedRepository({ [SOURCE]: sourceWithUnwraps(1) }, (root) => {
    const result = runRatchet(root, ["check", "--json"]);
    assert.equal(result.status, 0, result.stderr);
    const rows = JSON.parse(result.stdout) as JsonRow[];
    assert.equal(rows.length, METRIC_DEFINITIONS.length + COVERAGE_METRICS.length);
    for (const row of rows) {
      assert.deepEqual(Object.keys(row).sort(), [
        "actual",
        "baseline",
        "delta",
        "metric",
        "status",
      ]);
    }
    const unwrap = rows.find((row) => row.metric === "prod_unwrap");
    assert.deepEqual(unwrap, {
      metric: "prod_unwrap",
      baseline: 1,
      actual: 1,
      delta: 0,
      status: "pass",
    });
    const coverage = rows.find((row) => row.metric === "coverage_overall");
    assert.ok(coverage !== undefined);
    assert.equal(coverage.actual, null);
    assert.equal(coverage.delta, null);
    assert.equal(coverage.status, "unmeasured");
  });
});

void test("--explain prints the rule for every metric", () => {
  withUpdatedRepository({}, (root) => {
    const result = runRatchet(root, ["check", "--explain"]);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /## Ratchet metric rules/);
    assert.match(result.stdout, /`prod_unwrap` \(ceiling\): Code-only/);
    assert.match(result.stdout, /`coverage_overall` \(coverage\):/);
  });
});

void test("appends the Markdown table to GITHUB_STEP_SUMMARY", () => {
  withUpdatedRepository({}, (root) => {
    const summary = join(root, "step-summary.md");
    const result = runRatchet(root, ["check"], summary);
    assert.equal(result.status, 0, result.stderr);
    const written = readFileSync(summary, "utf8");
    assert.match(written, /\| Metric \| Baseline \| Actual \| Delta \| Status \|/);
    assert.match(written, /\| prod_unwrap \|/);
  });
});
