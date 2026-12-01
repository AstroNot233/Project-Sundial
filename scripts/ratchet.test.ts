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
import { computeMetrics } from "./ratchet-metrics.ts";
import { findLines, stripRust } from "./ratchet-rust.ts";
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

const RUST_SOURCE = [
  "pub fn comments() {",
  "    // real().unwrap() and unsafe are prose",
  '    let normal = "real().unwrap() unsafe";',
  '    let byte = b"unsafe";',
  '    let raw = r#"unsafe real().unwrap()"#;',
  '    let byte_raw = br##"unsafe"##;',
  "    /* outer /* nested real().unwrap() */ unsafe */",
  "    let quoted = '\"';",
  "    fn borrow<'a>(value: &'a str) -> &'a str { value }",
  "    let real = value.unwrap();",
  "    unsafe { work() };",
  "}",
  "// #[test] in a comment is not a test",
  'const FAKE_TEST: &str = "#[tokio::test]";',
  "#[tokio::test(start_paused = true)]",
  "async fn parameterized() {}",
].join("\n");
const UNWRAP_LINE = 10;
const UNSAFE_LINE = 11;
const CRLF_LINE_COUNT = 2;
const UPDATED_UNWRAPS = 3;
const UPDATED_NODE_TESTS = 4;
const SHEAR_IGNORED_ENTRIES = 2;
const UNSAFE_ALLOWLIST_ENTRIES = 3;
const NODE_TEST_PAIR = 2;
const LITERAL_QUOTE_END = 4;
const TWO_POLICY_ENTRIES = 2;
const DELIMITER_OFFSET = 1;
const DELIMITER_TUPLE_ENTRIES = 1;
const UNSAFE_EXPORT_AND_NATIVE = 2;
const COMMENTED_ALLOW_ENTRIES = 4;
const TS_ANY_ANNOTATIONS = 1;

void test("blanks comments and strings while preserving real code lines", () => {
  const stripped = stripRust(RUST_SOURCE);
  assert.deepEqual(findLines(stripped, "\\.unwrap\\s*\\("), [UNWRAP_LINE]);
  assert.deepEqual(findLines(stripped, "\\bunsafe\\b"), [UNSAFE_LINE]);
  assert.ok(stripped.includes("fn borrow<'a>(value: &'a str) -> &'a str { value }"));
  assert.equal(findLines(stripped, "\\breal\\b").length, 1);
});

void test("normalises CRLF text and Windows paths", () => {
  assert.equal(normalizeText("first\r\nsecond\r\n"), "first\nsecond\n");
  assert.equal(normalizePath("apps\\core\\lib.rs"), "apps/core/lib.rs");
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
    1,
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

void test("code-only counters ignore comments and strings", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml":
      "[workspace]\n\n[package.metadata.cargo-shear]\n# ignored = [\"fake\"]\nignored = ['alpha', 'beta']\n\n[workspace.lints.clippy]\ntype_complexity = { level = 'allow' }\n",
    "apps/example/src/lib.rs": RUST_SOURCE,
    "deny.toml":
      '[licenses]\nexceptions = [{ name = "one", allow = ["MIT", "Apache-2.0"] }]\n',
    "scripts/sample.test.ts":
      '// void test("commented", () => {});\nconst fake = "void test(";\nvoid test("real", () => {});\n',
    "tests/tests/filesystem_paths/rules.rs":
      'const EXCEPTIONS: &[(&str, &str, &[&str])] = &[\n    // (fake entry)\n    ("a", "b", &[]),\n];\n',
    "tests/tests/unsafe_boundaries.rs":
      'const EXPORTS: &[(&str, &str)] = &[\n    // (fake entry)\n    ("a.rs", "symbol"),\n];\nconst NATIVE: &str = "native.rs";\nfn permits_containment() { matches!(("a", Some("one"))) }\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("prod_unwrap")?.actual, 1);
    assert.equal(metrics.get("prod_expect")?.actual, 0);
    assert.equal(metrics.get("allow_expect_total")?.actual, 0);
    assert.equal(metrics.get("rust_test_count")?.actual, 1);
    assert.equal(metrics.get("node_test_count")?.actual, 1);
    assert.equal(metrics.get("workspace_lint_allows")?.actual, 1);
    assert.equal(
      metrics.get("cargo_shear_ignored_deps")?.actual,
      SHEAR_IGNORED_ENTRIES,
    );
    assert.equal(metrics.get("deny_exceptions")?.actual, 1);
    assert.equal(
      metrics.get("unsafe_allowlist_entries")?.actual,
      UNSAFE_ALLOWLIST_ENTRIES,
    );
    assert.equal(metrics.get("path_policy_exceptions")?.actual, 1);
    assert.equal(metrics.get("files_at_or_above_400")?.actual, 0);
    assert.equal(metrics.get("todo_markers")?.actual, 0);
  } finally {
    removeRepository(root);
  }
});

void test("node test counts ignore block comments and template strings", () => {
  const sample = [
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
  const malformed = baselineTemplate().replace(
    "prod_unwrap = 0",
    "[metrics]\nprod_unwrap = 0",
  );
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
