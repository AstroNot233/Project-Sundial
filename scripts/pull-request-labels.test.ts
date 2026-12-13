// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Tests for path-to-module mapping.

import assert from "node:assert/strict";
import { test } from "node:test";

import { modulesForPaths } from "./pull-request-labels.ts";

void test("a system crate maps to its module", () => {
  assert.deepEqual(modulesForPaths(["backend/owners/network/src/lib.rs"]), ["network"]);
  assert.deepEqual(modulesForPaths(["backend/owners/content/mod_metadata/src/lib.rs"]), [
    "mod-metadata",
  ]);
  assert.deepEqual(modulesForPaths(["backend/owners/content/content_index/src/lib.rs"]), [
    "content",
  ]);
  assert.deepEqual(modulesForPaths(["backend/owners/content/catalog/src/modrinth.rs"]), ["content"]);
  assert.deepEqual(modulesForPaths(["backend/owners/download_engine/src/engine.rs"]), ["network"]);
  assert.deepEqual(modulesForPaths(["backend/owners/java_discovery/src/scan.rs"]), ["domain"]);
  assert.deepEqual(modulesForPaths(["backend/owners/installation/install_runtime/src/session.rs"]), ["install"]);
});

void test("the aggregator maps to domain", () => {
  assert.deepEqual(modulesForPaths(["backend/core/src/lib.rs"]), ["domain"]);
});

void test("ui and frontend are distinct modules", () => {
  assert.deepEqual(modulesForPaths(["frontend/ui/src/lib.rs"]), ["ui"]);
  assert.deepEqual(modulesForPaths(["frontend/content-render/src/lib.rs"]), ["ui"]);
  assert.deepEqual(modulesForPaths(["frontend/app/src/lib.rs"]), ["frontend"]);
});

void test("platform shells map to platforms", () => {
  assert.deepEqual(modulesForPaths(["host/windows/src/main.rs"]), [
    "platforms",
  ]);
});

void test("scheduler packages map to the scheduler module", () => {
  assert.deepEqual(modulesForPaths(["shared/scheduler/src/lib.rs"]), [
    "scheduler",
  ]);
  assert.deepEqual(modulesForPaths(["shared/scheduler-backend/src/lib.rs"]), [
    "scheduler",
  ]);
});

void test("the host entry maps to platforms", () => {
  assert.deepEqual(modulesForPaths(["host/entry/src/lib.rs"]), ["platforms"]);
});

void test("Lab and seed map changes map to their owning areas", () => {
  assert.deepEqual(modulesForPaths(["frontend/lab/src/lib.rs"]), ["frontend"]);
  assert.deepEqual(modulesForPaths(["backend/owners/minecraft/seed_map/src/lib.rs"]), ["domain"]);
});

void test("tests, scripts and CI map to repository", () => {
  assert.deepEqual(modulesForPaths(["scripts/turbo.ts"]), ["repository"]);
  assert.deepEqual(modulesForPaths([".github/workflows/ci.yml"]), ["repository"]);
  assert.deepEqual(modulesForPaths(["tests/tests/spi_contract.rs"]), [
    "repository",
  ]);
  assert.deepEqual(modulesForPaths(["shared/attributes/src/lib.rs"]), [
    "repository",
  ]);
});

void test("root manifests map to repository", () => {
  assert.deepEqual(modulesForPaths(["Cargo.toml"]), ["repository"]);
  assert.deepEqual(modulesForPaths(["turbo.jsonc"]), ["repository"]);
});

void test("several modules are deduplicated and sorted", () => {
  assert.deepEqual(
    modulesForPaths([
      "backend/owners/network/src/lib.rs",
      "frontend/ui/src/lib.rs",
      "backend/owners/network/src/other.rs",
      "frontend/app/src/lib.rs",
    ]),
    ["frontend", "network", "ui"],
  );
});

void test("an unknown path yields nothing", () => {
  assert.deepEqual(modulesForPaths(["README.md"]), []);
});
