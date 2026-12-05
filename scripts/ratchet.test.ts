// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { parseBaseline, rewriteBaseline } from "./ratchet-baseline.ts";
import {
  baseFiles,
  baselineTemplate,
  createRepository,
  removeRepository,
  writeFixture,
} from "./ratchet-fixtures.ts";
import { COUNTER_VERSION, computeMetrics } from "./ratchet-metrics.ts";
import {
  RepositorySnapshot,
  normalizePath,
  normalizeText,
} from "./ratchet-snapshot.ts";
import {
  countTopLevelEntries,
  matchingDelimiter,
  skipQuoted,
} from "./ratchet-toml.ts";

const CRLF_LINE_COUNT = 2;
const UPDATED_UNWRAPS = 3;
const UPDATED_NODE_TESTS = 4;
const NODE_TEST_PAIR = 2;
const LITERAL_QUOTE_END = 4;
const TWO_POLICY_ENTRIES = 2;
const DELIMITER_OFFSET = 1;
const DELIMITER_TUPLE_ENTRIES = 1;
const UNSAFE_EXPORT_AND_NATIVE = 2;
const COMMENTED_ALLOW_ENTRIES = 4;
const TS_ANY_ANNOTATIONS = 1;
const TS_ANY_IN_TEMPLATE = 2;
const DENY_EXCEPTION_ENTRIES = 5;

void test("normalises CRLF text and Windows paths", () => {
  assert.equal(normalizeText("first\r\nsecond\r\n"), "first\nsecond\n");
  assert.equal(normalizePath("backend\\core\\lib.rs"), "backend/core/lib.rs");
  assert.equal(normalizePath("scripts/ratchet.ts"), "scripts/ratchet.ts");
});

void test("reads tracked files only and normalises their CRLF content", () => {
  const root = createRepository({
    ...baseFiles(),
    "src/crlf.rs": "first\r\nsecond\r\n",
  });
  try {
    writeFixture(root, "untracked.txt", "not tracked\n");
    const snapshot = new RepositorySnapshot(root);
    assert.equal(snapshot.readText("src/crlf.rs"), "first\nsecond\n");
    assert.equal(snapshot.lineCount("src/crlf.rs"), CRLF_LINE_COUNT);
    assert.equal(snapshot.files.includes("src/crlf.rs"), true);
    assert.equal(snapshot.files.includes("untracked.txt"), false);
    rmSync(join(root, "src/crlf.rs"));
    const afterDeletion = new RepositorySnapshot(root);
    assert.equal(afterDeletion.files.includes("src/crlf.rs"), false);
  } finally {
    removeRepository(root);
  }
});

void test("update preserves the SPDX header, comments and key order", () => {
  const original = baselineTemplate().replace(
    "prod_unwrap = 0",
    "prod_unwrap = 0 # keep me",
  );
  const rewrite = rewriteBaseline(
    original,
    new Map([
      ["prod_unwrap", UPDATED_UNWRAPS],
      ["node_test_count", UPDATED_NODE_TESTS],
    ]),
    "abc123",
    COUNTER_VERSION,
  );
  assert.ok(
    rewrite.text.startsWith("# SPDX" + "-FileCopyrightText: 2026 Axolotl Team"),
  );
  assert.ok(rewrite.text.includes("# Keep this comment: update must preserve comments and key order."));
  assert.ok(rewrite.text.includes("prod_unwrap = 3 # keep me"));
  assert.ok(rewrite.text.includes("node_test_count = 4"));
  assert.ok(rewrite.text.includes("allow_expect_total = 0"));
  assert.ok(rewrite.text.includes('measured_at = "abc123"'));
  const order = [
    "allow_expect_total",
    "prod_unwrap",
    "node_test_count",
    "coverage_overall",
  ].map((key) => rewrite.text.indexOf(`${key} =`));
  assert.deepEqual(order, [...order].sort((left, right) => left - right));
  assert.deepEqual(
    rewrite.changes.map((change) => change.key),
    ["measured_at", "prod_unwrap", "node_test_count"],
  );
  const parsed = parseBaseline(rewrite.text);
  assert.equal(parsed.measuredAt, "abc123");
  assert.equal(parsed.numbers.get("prod_unwrap"), UPDATED_UNWRAPS);
  assert.equal(parsed.numbers.get("coverage_overall"), 0);
  assert.equal(parsed.coverageMeasured, false);
});

void test("a duplicate baseline key is rejected", () => {
  const duplicated = `${baselineTemplate()}\nallow_expect_total = 1\n`;
  assert.throws(() => parseBaseline(duplicated), /duplicate key allow_expect_total/);
});

void test("node test counts ignore block comments and template strings", () => {
  const sample = [
    'import { test, it } from "node:test";',
    '// test("line comment", () => {});',
    '/* it("block comment", () => {});',
    'test("multi-line block test", () => {});',
    'it("multi-line block it", () => {});',
    "*/",
    "const first = `",
    'test("template test", () => {});',
    'it("template it", () => {});',
    "`;",
    "void test(`template ${first} title`, () => {});",
    'void it("real it", () => {});',
    '// test("trailing comment", () => {});',
  ].join("\n");
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.test.ts": sample,
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("node_test_count")?.actual, NODE_TEST_PAIR);
  } finally {
    removeRepository(root);
  }
});

void test("literal TOML strings treat backslashes literally", () => {
  const trailingBackslash = "'a\\', 'b'";
  assert.equal(skipQuoted(trailingBackslash, 0), LITERAL_QUOTE_END);
  assert.equal(countTopLevelEntries(trailingBackslash), TWO_POLICY_ENTRIES);

  const windowsPath = "'C:\\path\\', 'next'";
  assert.equal(skipQuoted(windowsPath, 0), windowsPath.indexOf(","));
  assert.equal(countTopLevelEntries(windowsPath), TWO_POLICY_ENTRIES);
  assert.equal(
    matchingDelimiter(`[${windowsPath}]`, 0, "[", "]"),
    windowsPath.length + DELIMITER_OFFSET,
  );

  assert.equal(
    countTopLevelEntries("'foo\\nbar', \"baz\""),
    TWO_POLICY_ENTRIES,
  );
});

void test("single-quoted policy entries are counted", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml":
      "[workspace]\n\n[package.metadata.cargo-shear]\nignored = ['left\\', 'right']\n",
    "deny.toml": "[licenses]\nexceptions = ['a\\', 'b']\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("cargo_shear_ignored_deps")?.actual,
      TWO_POLICY_ENTRIES,
    );
    assert.equal(metrics.get("deny_exceptions")?.actual, TWO_POLICY_ENTRIES);
  } finally {
    removeRepository(root);
  }
});

void test("delimiter matching ignores comments with closing brackets", () => {
  const root = createRepository({
    ...baseFiles(),
    "deny.toml": "[licenses]\nexceptions = [\n  # ]\n  'a',\n]\n",
    "tests/tests/filesystem_paths/rules.rs":
      "const EXCEPTIONS: &[(&str, &str, &[&str])] = &[\n    // ]\n    (\"a\", \"b\", &[]),\n];\n",
    "tests/tests/unsafe_boundaries.rs":
      "const EXPORTS: &[(&str, &str)] = &[\n    // ]\n    (\"a\", \"b\"),\n];\nconst NATIVE: &str = \"native.rs\";\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("deny_exceptions")?.actual,
      DELIMITER_TUPLE_ENTRIES,
    );
    assert.equal(
      metrics.get("path_policy_exceptions")?.actual,
      DELIMITER_TUPLE_ENTRIES,
    );
    assert.equal(
      metrics.get("unsafe_allowlist_entries")?.actual,
      UNSAFE_EXPORT_AND_NATIVE,
    );
  } finally {
    removeRepository(root);
  }
});

void test("workspace lint allows accept trailing comments", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml":
      "[workspace]\n\n[workspace.lints.clippy]\nplain = \"allow\" # reason\nliteral = 'allow' # reason\ntable = { level = \"allow\" } # reason\nliteral_table = { level = 'allow' } # reason\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("workspace_lint_allows")?.actual,
      COMMENTED_ALLOW_ENTRIES,
    );
  } finally {
    removeRepository(root);
  }
});

void test("node test counts include calls split after the name", () => {
  const sample = [
    'import { test, it } from "node:test";',
    "test",
    '("split", () => {});',
    "void it",
    '("split it", () => {});',
  ].join("\n");
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.test.ts": sample,
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("node_test_count")?.actual, NODE_TEST_PAIR);
  } finally {
    removeRepository(root);
  }
});

void test("tracked symlinks are excluded and refused", (context) => {
  const root = createRepository({
    ...baseFiles(),
    "linked.txt": "placeholder\n",
  });
  const outside = mkdtempSync(join(tmpdir(), "ratchet-outside-"));
  try {
    writeFileSync(join(outside, "target.txt"), "outside\n");
    rmSync(join(root, "linked.txt"));
    try {
      symlinkSync(join(outside, "target.txt"), join(root, "linked.txt"), "file");
    } catch (error) {
      context.skip(`symlinks unavailable: ${String(error)}`);
      return;
    }
    const snapshot = new RepositorySnapshot(root);
    assert.equal(snapshot.files.includes("linked.txt"), false);
    assert.throws(
      () => snapshot.readText("linked.txt"),
      /refusing to read non-regular file/,
    );
  } finally {
    removeRepository(root);
    rmSync(outside, { recursive: true, force: true });
  }
});

void test("a baseline table header is rejected", () => {
  const malformed = baselineTemplate().replace("prod_unwrap = 0", "[metrics]\nprod_unwrap = 0");
  assert.throws(() => parseBaseline(malformed), /unsupported line \[metrics\]/);
});

void test("ts_any ignores comments and strings", () => {
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.ts":
      '// note: any value\nconst fake = ": any";\nconst real: any = 1;\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("ts_any")?.actual, TS_ANY_ANNOTATIONS);
  } finally {
    removeRepository(root);
  }
});

void test("quoted TOML policy keys are counted", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml":
      '[workspace]\n\n[package.metadata.cargo-shear]\n\'ignored\' = [\'alpha\', \'beta\']\n\n[workspace.lints.clippy]\n"plain_lint" = "allow"\n\'literal_lint\' = \'allow\'\n',
    "deny.toml": '[licenses]\n"exceptions" = [\'a\', \'b\']\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("cargo_shear_ignored_deps")?.actual, TWO_POLICY_ENTRIES);
    assert.equal(metrics.get("workspace_lint_allows")?.actual, TWO_POLICY_ENTRIES);
    assert.equal(metrics.get("deny_exceptions")?.actual, TWO_POLICY_ENTRIES);
  } finally {
    removeRepository(root);
  }
});

void test("ts_any counts annotations inside template interpolations", () => {
  const source = [
    "const label = `start ${(() => {",
    "  // A } brace in a comment must not close the interpolation.",
    '  const text = "}";',
    "  const nested = `inner ${((value: any) => value)(input)}`;",
    "  if (ready) /error: any/.test(text);",
    "  return nested;",
    "})()} end`;",
    "const real: any = 1;",
    "",
  ].join("\n");
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.ts": source,
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("ts_any")?.actual, TS_ANY_IN_TEMPLATE);
  } finally {
    removeRepository(root);
  }
});

void test("POSIX tracked names keep backslashes for filesystem access", (context) => {
  if (process.platform === "win32") {
    context.skip("POSIX-only backslash filename");
    return;
  }
  const literal = "folder\\name.rs";
  const root = createRepository({
    ...baseFiles(),
    [literal]: "pub fn example() {}\n",
  });
  try {
    const snapshot = new RepositorySnapshot(root);
    assert.equal(snapshot.files.includes("folder/name.rs"), true);
    assert.equal(snapshot.readText("folder/name.rs"), "pub fn example() {}\n");
  } finally {
    removeRepository(root);
  }
});

void test("scalar deny options are not counted as exception arrays", () => {
  const root = createRepository({
    ...baseFiles(),
    "deny.toml":
      '[licenses.private]\nignore = true\n\n[bans]\nmultiple-versions = "warn"\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("deny_exceptions")?.actual, 0);
  } finally {
    removeRepository(root);
  }
});

void test("skip-tree, allow-git and allow-registry exceptions are counted", () => {
  const root = createRepository({
    ...baseFiles(),
    "deny.toml":
      '[bans]\n\nskip-tree = [{ name = "alpha" }, { name = "beta" }]\n\n[sources]\nallow-git = ["https://example.com/one", "https://example.com/two"]\nallow-registry = ["https://example.com/index"]\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("deny_exceptions")?.actual,
      DENY_EXCEPTION_ENTRIES,
    );
    const firstExceptionLine = 3;
    assert.deepEqual(metrics.get("deny_exceptions")?.offenders[0], { path: "deny.toml", line: firstExceptionLine });
  } finally {
    removeRepository(root);
  }
});

void test("banning crates does not count as exception debt", () => {
  const root = createRepository({
    ...baseFiles(),
    "deny.toml": '[bans]\ndeny = ["alpha", "beta"]\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("deny_exceptions")?.actual, 0);
  } finally {
    removeRepository(root);
  }
});
