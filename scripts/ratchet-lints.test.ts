// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import { baseFiles, createRepository, removeRepository } from "./ratchet-fixtures.ts";
import { cargoLintInheritanceExceptions, workspaceLintAllows } from "./ratchet-lints.ts";
import { RepositorySnapshot } from "./ratchet-snapshot.ts";

void test("Cargo lint inheritance and individual allows have separate ceilings", () => {
  const packageSection = '[package]\nname = "fixture"\n';
  const local = "apps/local/Cargo.toml";
  const missing = "apps/missing/Cargo.toml";
  const localAllowLine = 4;
  const root = createRepository({
    ...baseFiles(),
    "Cargo.toml": '[workspace.lints]\nrust = { unsafe_code = "allow", unused = { level = "allow", priority = 0 }, warnings = "deny" }\n',
    [local]: `${packageSection}[lints]\n"clippy" = { fixture_rule = { level = "allow" } } # rationale\n`,
    [missing]: `${packageSection}[package.metadata.lints]\nworkspace = true\nfixture_rule = "allow"\n`,
    "apps/inherited/Cargo.toml": `${packageSection}[lints]\n"workspace" = true # rationale\n`,
    "apps/dotted/Cargo.toml": `lints . workspace = true\n${packageSection}`,
    "apps/inline/Cargo.toml": `lints = { workspace = true }\n${packageSection}`,
  });
  try {
    const snapshot = new RepositorySnapshot(root);
    const workspaceLintLine = 2;
    assert.deepEqual(workspaceLintAllows(snapshot).offenders, [
      { path: "Cargo.toml", line: workspaceLintLine },
      { path: "Cargo.toml", line: workspaceLintLine },
      { path: local, line: localAllowLine },
    ]);
    assert.deepEqual(cargoLintInheritanceExceptions(snapshot).offenders, [
      { path: local, line: 1 },
      { path: missing, line: 1 },
    ]);
  } finally {
    removeRepository(root);
  }
});
