// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import { baseFiles, createRepository, removeRepository } from "./ratchet-fixtures.ts";
import { RepositorySnapshot } from "./ratchet-snapshot.ts";
import { typeScriptMetric } from "./ratchet-typescript.ts";

void test("TypeScript directives are measured only in comments", () => {
  const path = "scripts/sample.tsx";
  const ignore = "// @ts-ignore";
  const ignoreWithSuffix = "// @ts-ignorefoo";
  const eslint = "const first = value; // eslint-disable-line fixture-rule";
  const expectError = "* @ts-expect-error */";
  const source = [
    'const view = <span>// @ts-ignore</span>;',
    'const string = "/* eslint-disable */";',
    'const template = `// @ts-expect-error`;',
    ignore,
    eslint,
    "//// @ts-ignore",
    ignoreWithSuffix,
    "const suffix = value;",
    "/* Reason for the suppression.",
    expectError,
    "const second = value;",
  ];
  const root = createRepository({ ...baseFiles(), [path]: source.join("\n") });
  try {
    const snapshot = new RepositorySnapshot(root);
    for (const [metric, commentLines] of [
      ["ts_ignore", [ignore, ignoreWithSuffix]],
      ["ts_eslint_disable", [eslint]],
      ["ts_expect_error", [expectError]],
    ] as const) {
      assert.deepEqual(typeScriptMetric(metric)(snapshot), {
        actual: commentLines.length,
        offenders: commentLines.map((text) => ({ path, line: source.indexOf(text) + 1 })),
      });
    }
  } finally {
    removeRepository(root);
  }
});

void test("inline ESLint rule configuration counts as an override", () => {
  const path = "scripts/sample.ts";
  const overrides = [
    '/* eslint fixture-rule: "off" */',
    '/* eslint "another-rule": [0] */',
  ];
  const source = [...overrides, 'const prose = "/* eslint fixture-rule: 0 */";'];
  const root = createRepository({ ...baseFiles(), [path]: source.join("\n") });
  try {
    const offenders = overrides.map((_, index) => ({ path, line: index + 1 }));
    assert.deepEqual(typeScriptMetric("ts_eslint_disable")(new RepositorySnapshot(root)), {
      actual: offenders.length,
      offenders,
    });
  } finally {
    removeRepository(root);
  }
});

void test("Node test declarations include only, skip and todo calls", () => {
  const path = "scripts/sample.test.ts";
  const imports = [
    'import test, { it as spec } from "node:test";',
    'import * as node from "node:test";',
    'import { it } from "./helper.ts";',
  ];
  const tests = [
    'void test("normal", () => {});',
    'void test["only"]("focused", () => {});',
    'void spec.skip("skipped", () => {});',
    'void node["test"].todo("planned");',
  ];
  const unrelated = [
    'other.skip("unrelated");',
    'test.custom("unrelated");',
    'it("external helper");',
    'function wrapper(test) { test("parameter"); }',
    '{ const spec = helper; spec("local helper"); }',
  ];
  const source = [...imports, ...tests, ...unrelated].join("\n");
  const root = createRepository({ ...baseFiles(), [path]: source });
  try {
    assert.deepEqual(typeScriptMetric("node_test_count")(new RepositorySnapshot(root)), {
      actual: tests.length,
      offenders: tests.map((_, index) => ({ path, line: imports.length + index + 1 })),
    });
  } finally {
    removeRepository(root);
  }
});
