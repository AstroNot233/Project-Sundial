// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";
import { labelChanges, workspaceVersion } from "../../scripts/apply-pull-request-labels.ts";

void test("takes the workspace package version from the target manifest", () => {
  assert.equal(workspaceVersion(`
[package]
version = "1.0.0"

[workspace.package]
version = "2.1.0-rc.1"

[workspace.dependencies]
example = "3.0.0"
`), "2.1.0-rc.1");
  assert.equal(workspaceVersion('[package]\nversion = "1.0.0"\n'), undefined);
});

void test("keeps the reviewed label and removes conflicting and superseded labels", () => {
  assert.deepEqual(labelChanges(
    ["status: reviewed", "status: unreviewed", "version: 1.0.0", "keep"],
    ["state"], ["APPROVED"], "version: 2.0.0",
  ), { add: ["module: state", "version: 2.0.0"], remove: ["status: unreviewed", "version: 1.0.0"] });
});

void test("a dismissal clears the reviewed label only when no active decision remains", () => {
  assert.deepEqual(labelChanges(["status: reviewed"], [], ["DISMISSED", "COMMENTED"]), {
    add: ["status: unreviewed"], remove: ["status: reviewed"],
  });
  assert.deepEqual(labelChanges(["status: reviewed"], [], ["DISMISSED", "CHANGES_REQUESTED"]), {
    add: [], remove: [],
  });
});
