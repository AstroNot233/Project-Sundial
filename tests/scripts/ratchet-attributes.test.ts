// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  baseFiles,
  createRepository,
  removeRepository,
  runRatchet,
  updatedRepository,
  writeFixture,
} from "../../scripts/ratchet-fixtures.ts";
import { computeMetrics } from "../../scripts/ratchet-metrics.ts";
import { RepositorySnapshot } from "../../scripts/ratchet-snapshot.ts";

const EXPECTED_MARKERS = 5;
const LINE_THREE = 3;
const LINE_EIGHT = 8;
const LINE_SIXTEEN = 16;
const LINE_NINETEEN = 19;
const LINE_TWENTY_TWO = 22;

void test("counts production #[compat(...)] markers while ignoring comments, strings and tests", () => {
  const productionSample = [
    "// #[compat(reason = \"comment\", remove_when = \"never\")]",
    "const TEXT: &str = \"#[compat(reason = \\\"literal\\\", remove_when = \\\"never\\\")]\";",
    "#[compat(reason = \"legacy key\", remove_when = \"schema 2\")]",
    "fn first() {}",
    "",
    "#[axlauncher_attributes::compat_scope]",
    "enum Format {",
    "    #[axlauncher_attributes::compat(",
    "        reason = \"legacy variant\",",
    "        remove_when = \"schema 2\",",
    "    )]",
    "    Legacy,",
    "    Current,",
    "}",
    "",
    "#[compat(reason = \"second\", remove_when = \"1.19+\")]",
    "fn second() {}",
    "",
    "#[ compat(reason = \"spaced\", remove_when = \"1.20+\")]",
    "fn spaced() {}",
    "",
    "#[::axlauncher_attributes::compat(reason = \"rooted\", remove_when = \"1.21+\")]",
    "fn rooted() {}",
    "",
  ].join("\n");

  const root = createRepository({
    ...baseFiles(),
    "apps/example/src/lib.rs": productionSample,
    "tests/tests/sample.rs":
      "#[compat(reason = \"test fixture\", remove_when = \"never\")]\nfn ignored() {}\n",
  });
  try {
    const snapshot = new RepositorySnapshot(root);
    const measured = computeMetrics(snapshot).get("compat_branches");
    assert.ok(measured !== undefined);
    assert.equal(measured.actual, EXPECTED_MARKERS);
    assert.deepEqual(measured.offenders, [
      { path: "apps/example/src/lib.rs", line: LINE_THREE },
      { path: "apps/example/src/lib.rs", line: LINE_EIGHT },
      { path: "apps/example/src/lib.rs", line: LINE_SIXTEEN },
      { path: "apps/example/src/lib.rs", line: LINE_NINETEEN },
      { path: "apps/example/src/lib.rs", line: LINE_TWENTY_TWO },
    ]);
  } finally {
    removeRepository(root);
  }
});

void test("ratchet check fails with file and line when a new #[compat] branch is added", () => {
  const root = updatedRepository({
    "apps/example/src/lib.rs": "pub fn clean() {}\n",
  });
  try {
    writeFixture(
      root,
      "apps/example/src/lib.rs",
      "#[compat(reason = \"legacy\", remove_when = \"v2\")]\npub fn legacy() {}\n",
    );
    const result = runRatchet(root, ["check"]);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /FAIL compat_branches: baseline 0, actual 1/);
    assert.match(result.stderr, /apps\/example\/src\/lib\.rs:1/);
  } finally {
    removeRepository(root);
  }
});
