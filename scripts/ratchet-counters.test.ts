// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import { MAX_LINES } from "./check-file-length.ts";

import {
  baseFiles,
  createRepository,
  removeRepository,
} from "./ratchet-fixtures.ts";
import { duplicateCrates } from "./ratchet-lockfile.ts";
import { computeMetrics } from "./ratchet-metrics.ts";
import { findLines, stripRust } from "./ratchet-rust.ts";
import { RepositorySnapshot } from "./ratchet-snapshot.ts";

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
const SHEAR_IGNORED_ENTRIES = 2;
const UNSAFE_ALLOWLIST_ENTRIES = 3;
const TS_ANY_ANNOTATIONS = 1;
const EXPLICIT_ANY_FORMS = 6;
const DUPLICATE_CRATES = 1;
const DUPLICATE_CRATE_LINE = 2;
const SHEAR_HEADER_ENTRIES = 2;
const CONFIGURED_LINT_ALLOWS = 2;
const CONFIGURED_EXPECT_ATTRIBUTES = 1;
const SHEAR_COMMENTED_ENTRIES = 2;
const TWO_CONTAINMENT_ENTRIES = 2;

void test("blanks comments and strings while preserving real code lines", () => {
  const stripped = stripRust(RUST_SOURCE);
  assert.deepEqual(findLines(stripped, "\\.unwrap\\s*\\("), [UNWRAP_LINE]);
  assert.deepEqual(findLines(stripped, "\\bunsafe\\b"), [UNSAFE_LINE]);
  assert.ok(stripped.includes("fn borrow<'a>(value: &'a str) -> &'a str { value }"));
  assert.equal(findLines(stripped, "\\breal\\b").length, 1);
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
      'import { test } from "node:test";\n// void test("commented", () => {});\nconst fake = "void test(";\nvoid test("real", () => {});\n',
    "tests/tests/filesystem_paths/rules.rs":
      'const EXCEPTIONS: &[(&str, &str, &[&str])] = &[\n    // (fake entry)\n    ("a", "b", &[]),\n];\n',
    "tests/tests/unsafe_boundaries.rs":
      'const EXPORTS_EXTRA: &[(&str, &str)] = &[];\nconst EXPORTS: &[(&str, &str)] = &[\n    // (fake entry)\n    ("a.rs", "symbol"),\n];\nconst NATIVE: &str = "native.rs";\nfn permits_containment_extra(&self) -> bool { false }\nfn permits_containment(&self) -> bool { matches!((self.file, self.function.as_deref()), ("a", Some("one"))) }\n',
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

void test("ts_any ignores regexes after control-flow conditions", () => {
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.ts":
      "if (ready) /error: any/.test(message);\nwhile (ready) /again: any/.test(message);\nconst real: any = 1;\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("ts_any")?.actual, TS_ANY_ANNOTATIONS);
  } finally {
    removeRepository(root);
  }
});

void test("ts_any counts explicit any in types and assertions", () => {
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.ts": [
      "type Value = any;",
      "const asserted = input as any;",
      "const promised: Promise<any> = load();",
      "const boxed = <any>input;",
      "type Pair = [any];",
      "const annotated: any = input;",
      "const anything = value;",
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("ts_any")?.actual, EXPLICIT_ANY_FORMS);
  } finally {
    removeRepository(root);
  }
});

void test("duplicate crate metrics are computed once per snapshot", () => {
  const lockfile = [
    "[[package]]",
    'name = "alpha"',
    'version = "1.0.0"',
    "",
    "[[package]]",
    'name = "alpha"',
    'version = "2.0.0"',
    "",
  ].join("\n");
  const root = createRepository({
    ...baseFiles(),
    "Cargo.lock": lockfile,
  });
  try {
    const snapshot = new RepositorySnapshot(root);
    const first = duplicateCrates(snapshot);
    const second = duplicateCrates(snapshot);
    assert.equal(first, second);
    assert.equal(first.names.actual, DUPLICATE_CRATES);
    assert.equal(first.names.offenders[0]?.line, DUPLICATE_CRATE_LINE);
  } finally {
    removeRepository(root);
  }
});

void test("native loading counts raw string values", () => {
  const root = createRepository({
    ...baseFiles(),
    "tests/tests/unsafe_boundaries.rs": 'const NATIVE: &str = r#"native.rs"#;\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("unsafe_allowlist_entries")?.actual, 1);
  } finally {
    removeRepository(root);
  }
});

void test("containment comments and strings do not add allowlist entries", () => {
  const source = [
    'const EXPORTS: &[(&str, &str)] = &[];',
    "fn permits_containment(&self) -> bool {",
    '    // Some("comment")',
    '    let text = "Some(\\"string\\")";',
    '    let local = Some("local");',
    '    let unrelated: &\'static str = "other";',
    '    let ignored_match = matches!(local, Some("other"));',
    '    matches!((self.file, self.function.as_deref()), ("a", Some("one")))',
    "}",
    "",
  ].join("\n");
  const root = createRepository({
    ...baseFiles(),
    "tests/tests/unsafe_boundaries.rs": source,
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("unsafe_allowlist_entries")?.actual, 1);
  } finally {
    removeRepository(root);
  }
});

void test("ts_any does not count a value variable named any", () => {
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.ts":
      "declare const any: number;\nconst value = any;\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("ts_any")?.actual, 0);
  } finally {
    removeRepository(root);
  }
});

void test("TOML headers may contain spaces and trailing comments", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml": [
      "[workspace]",
      "[ package.metadata.cargo-shear ] # package ignores",
      "ignored = ['package_one']",
      "[ workspace.metadata.cargo-shear ] # workspace ignores",
      "ignored = ['workspace_one']",
      "[ workspace.lints ] # lint policy",
      'clippy.new_rule = "allow"',
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("cargo_shear_ignored_deps")?.actual,
      SHEAR_HEADER_ENTRIES,
    );
    assert.equal(metrics.get("workspace_lint_allows")?.actual, 1);
  } finally {
    removeRepository(root);
  }
});

void test("unrelated workspace settings do not count as lint allows", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml": '[workspace.lintspolicy]\nnew.rule = "allow"\n',
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("workspace_lint_allows")?.actual, 0);
  } finally {
    removeRepository(root);
  }
});

void test("cfg_attr allow and expect attributes are counted", () => {
  const root = createRepository({
    ...baseFiles(),
    "apps/example/src/lib.rs": [
      "#[cfg_attr(test, allow(clippy::unwrap_used))]",
      "fn allowed() {}",
      "#[cfg_attr(not(miri), expect(dead_code))]",
      "fn expected() {}",
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("allow_expect_total")?.actual,
      CONFIGURED_LINT_ALLOWS,
    );
    assert.equal(
      metrics.get("expect_total")?.actual,
      CONFIGURED_EXPECT_ATTRIBUTES,
    );
  } finally {
    removeRepository(root);
  }
});

void test("cargo-shear comments may contain closing brackets", () => {
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml": [
      "[package.metadata.cargo-shear]",
      "ignored = [",
      '  "first",',
      "  # see [issue] before the second entry",
      '  "second",',
      "]",
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("cargo_shear_ignored_deps")?.actual,
      SHEAR_COMMENTED_ENTRIES,
    );
  } finally {
    removeRepository(root);
  }
});

void test("tsx closing tags do not hide a later explicit any", () => {
  const root = createRepository({
    ...baseFiles(),
    "scripts/sample.tsx":
      "const element = <Widget>label: any</Widget>;\nconst value: any = input;\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.deepEqual(metrics.get("ts_any"), {
      actual: TS_ANY_ANNOTATIONS,
      offenders: [{ path: "scripts/sample.tsx", line: 2 }],
    });
  } finally {
    removeRepository(root);
  }
});

void test("wildcard containment arms add an allowlist entry", () => {
  const root = createRepository({
    ...baseFiles(),
    "tests/tests/unsafe_boundaries.rs": [
      "fn permits_containment(&self) -> bool {",
      '    matches!((self.file, self.function.as_deref()), ("x.rs", Some(_)) | _)',
      "}",
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(
      metrics.get("unsafe_allowlist_entries")?.actual,
      TWO_CONTAINMENT_ENTRIES,
    );
  } finally {
    removeRepository(root);
  }
});

void test("unsafe policy counts each path and function alternative", () => {
  const root = createRepository({
    ...baseFiles(),
    "tests/tests/unsafe_boundaries.rs": [
      'const NATIVE: &str = "native.rs"; fn permits_loading_extra(&self) -> bool { false }',
      "fn permits_loading(&self) -> bool {",
      '    self.file == NATIVE && matches!(self.function.as_deref(), Some("invoke" | "load"))',
      "}",
      "fn permits_containment(&self) -> bool {",
      "    matches!((self.file, self.function.as_deref()),",
      '        ("x.rs" | "y.rs", Some("first" | "second")) |',
      '        ("z.rs", None) | ("another.rs", function))',
      "}",
      "",
    ].join("\n"),
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    const nativeLine = 1;
    const loadingLine = 3;
    const pairLine = 7;
    const otherArmsLine = 8;
    const lines = [
      nativeLine,
      loadingLine, loadingLine,
      pairLine, pairLine, pairLine, pairLine,
      otherArmsLine, otherArmsLine,
    ];
    assert.equal(metrics.get("unsafe_allowlist_entries")?.actual, lines.length);
    assert.deepEqual(metrics.get("unsafe_allowlist_entries")?.offenders.map(({ line }) => line), lines);
  } finally {
    removeRepository(root);
  }
});

void test("tracked source below a target directory stays in the ratchet", () => {
  const path = "apps/example/src/target/source.rs";
  const root = createRepository({
    ...baseFiles(),
    [path]: "\n".repeat(MAX_LINES) + "fn covered() { value.unwrap(); }\n",
  });
  try {
    const metrics = computeMetrics(new RepositorySnapshot(root));
    assert.equal(metrics.get("prod_unwrap")?.actual, 1);
    assert.deepEqual(metrics.get("files_over_500")?.offenders, [{ path }]);
  } finally {
    removeRepository(root);
  }
});
