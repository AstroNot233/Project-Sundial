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
  const eslint = "const first = value; // eslint-disable-line fixture-rule";
  const expectError = "* @ts-expect-error */";
  const source = [
    'const view = <span>// @ts-ignore</span>;',
    'const string = "/* eslint-disable */";',
    'const template = `// @ts-expect-error`;',
    ignore,
    eslint,
    "/* Reason for the suppression.",
    expectError,
    "const second = value;",
  ];
  const root = createRepository({ ...baseFiles(), [path]: source.join("\n") });
  try {
    const snapshot = new RepositorySnapshot(root);
    for (const [metric, text] of [
      ["ts_ignore", ignore],
      ["ts_eslint_disable", eslint],
      ["ts_expect_error", expectError],
    ] as const) {
      assert.deepEqual(typeScriptMetric(metric)(snapshot), {
        actual: 1,
        offenders: [{ path, line: source.indexOf(text) + 1 }],
      });
    }
  } finally {
    removeRepository(root);
  }
});
