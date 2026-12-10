// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  MAX_LISTED_CYCLES,
  TRAVERSAL_DEPTH,
  buildReport,
  changedFileKind,
  crateDirectory,
  groupTests,
  mirroredCrate,
  moduleOf,
  touchedCycles,
  type AnalysisContext,
  type BuildReportInput,
} from "./impact-analysis.ts";
import { affectedInputPaths, decodeChangedPaths } from "./impact-pr.ts";

const SHA_LENGTH = 40;
const NODE_COUNT = 5929;
const INDEXED_FILES = 326;
const CHANGED_LIMIT_PLUS_ONE = 41;

const context: AnalysisContext = {
  repository: "Axolotl-Launcher/Project-Sundial",
  pullRequest: 34,
  headSha: "a".repeat(SHA_LENGTH),
  baseSha: "b".repeat(SHA_LENGTH),
  analyzedAt: "2026-11-27T00:00:00.000Z",
  analyzer: "codegraph@1.6.4",
  traversalDepth: TRAVERSAL_DEPTH,
};

function input(overrides: Partial<BuildReportInput> = {}): BuildReportInput {
  return {
    context,
    changedFiles: ["backend/owners/state/src/profile.rs"],
    affectedTests: ["tests/backend/owners/state/src/profile.rs"],
    affectedLookupOmitted: 0,
    cycles: [],
    index: {
      fileCount: INDEXED_FILES,
      nodeCount: NODE_COUNT,
      languages: ["rust", "typescript"],
      filesWithParseErrors: 0,
    },
    note: null,
    ...overrides,
  };
}

void test("Git paths preserve Unicode, quotes, boundary whitespace and line breaks", () => {
  const paths = [
    "\uFEFFleading-bom.ts",
    "scripts/café notes.ts",
    'scripts/"quoted".ts',
    " edge.ts ",
    "scripts/two\nlines.ts",
  ];
  assert.deepEqual(decodeChangedPaths(Buffer.from(`${paths.join("\0")}\0`)), paths);
  assert.deepEqual(decodeChangedPaths(Buffer.alloc(0)), []);
});

void test("affected lookup excludes paths CodeGraph would rewrite", () => {
  const supported = ["scripts/café notes.ts", "scripts/with\ta tab.ts"];
  const unsupported = [
    " leading.ts",
    "trailing.ts ",
    "scripts/two\nlines.ts",
    "scripts/return\rkey.ts",
    "scripts/literal\\slash.ts",
  ];
  assert.deepEqual(affectedInputPaths([...supported, ...unsupported]), supported);
  assert.deepEqual(affectedInputPaths(unsupported), []);
});

void test("only code files drive the analysis", () => {
  assert.equal(changedFileKind("backend/owners/state/src/profile.rs"), "source");
  assert.equal(changedFileKind("tests/backend/owners/state/src/profile.rs"), "test");
  assert.equal(changedFileKind("CONTRIBUTING.md"), "other");
  assert.equal(changedFileKind("Cargo.lock"), "other");
  assert.equal(changedFileKind("scripts/impact-pr.ts"), "source");
});

void test("crate directories follow the source and test trees", () => {
  assert.equal(crateDirectory("backend/owners/state/src/profile.rs"), "backend/owners/state");
  assert.equal(crateDirectory("backend/workers/accounts/src/lib.rs"), "backend/workers/accounts");
  assert.equal(crateDirectory("frontend/app/src/lib.rs"), "frontend/app");
  assert.equal(crateDirectory("frontend/content-render/src/images/svg.rs"), "frontend/content-render");
  assert.equal(crateDirectory("host/windows/src/main.rs"), "host/windows");
  assert.equal(crateDirectory("host/entry/src/lib.rs"), "host/entry");
  assert.equal(crateDirectory("shared/scheduler/src/lib.rs"), "shared/scheduler");
  assert.equal(
    crateDirectory("shared/scheduler-backend/src/pipeline.rs"),
    "shared/scheduler-backend",
  );
  assert.equal(crateDirectory("backend/workers/host/src/downloads.rs"), "backend/workers/host");
  assert.equal(crateDirectory("backend/core/src/desktop/java.rs"), "backend/core");
  assert.equal(
    crateDirectory("backend/owners/content/content_index/src/lib.rs"),
    "backend/owners/content/content_index",
  );
  assert.equal(
    crateDirectory("tests/backend/owners/storage/layout/src/paths.rs"),
    "tests/backend/owners/storage/layout",
  );
  assert.equal(crateDirectory("tests/backend/core/src/desktop/java.rs"), "tests/backend/core");
  assert.equal(
    crateDirectory("tests/backend/workers/download/src/lib/range_recovery.rs"),
    "tests/backend/workers/download",
  );
  assert.equal(crateDirectory("tests/host/entry/src/lib.rs"), "tests/host/entry");
  assert.equal(
    crateDirectory("tests/shared/scheduler/src/frontend.rs"),
    "tests/shared/scheduler",
  );
  assert.equal(crateDirectory("scripts/impact-pr.ts"), undefined);
  assert.equal(crateDirectory("backend"), undefined);
});

void test("module labels follow the triage script", () => {
  assert.equal(moduleOf("backend/owners/state/src/profile.rs"), "state");
  assert.equal(moduleOf("tests/backend/owners/state/src/profile.rs"), "state");
  assert.equal(moduleOf("backend/workers/accounts/src/lib.rs"), "domain");
  assert.equal(moduleOf("tests/backend/workers/accounts/src/lib.rs"), "domain");
  assert.equal(moduleOf("backend/contracts/spi/src/lib.rs"), "domain");
  assert.equal(moduleOf("tests/backend/contracts/spi/src/lib.rs"), "domain");
  assert.equal(moduleOf("backend/owners/content/mod_metadata/src/lib.rs"), "mod-metadata");
  assert.equal(moduleOf("backend/owners/content/content_index/src/lib.rs"), "content");
  assert.equal(moduleOf("frontend/app/src/lib.rs"), "frontend");
  assert.equal(moduleOf("frontend/ui/src/lib.rs"), "ui");
  assert.equal(moduleOf("tests/frontend/content-render/src/images.rs"), "ui");
  assert.equal(moduleOf("host/windows/build.rs"), "platforms");
  assert.equal(moduleOf("host/entry/src/lib.rs"), "platforms");
  assert.equal(moduleOf("tests/host/entry/src/lib.rs"), "platforms");
  assert.equal(moduleOf("shared/scheduler/src/lib.rs"), "scheduler");
  assert.equal(
    moduleOf("shared/scheduler-backend/src/pipeline.rs"),
    "scheduler",
  );
  assert.equal(moduleOf("scripts/impact-pr.ts"), "repository");
  assert.equal(moduleOf("tests/tests/spi_contract.rs"), "repository");
  assert.equal(moduleOf("tests/tools/mmc-convert/src/patches.rs"), "repository");
});

void test("a mirrored test resolves to its crate", () => {
  assert.equal(
    mirroredCrate("tests/backend/workers/download/src/lib/retry_tests.rs"),
    "backend/workers/download",
  );
  assert.equal(mirroredCrate("tests/host/entry/src/lib.rs"), "host/entry");
  assert.equal(
    mirroredCrate("tests/shared/scheduler/src/reply.rs"),
    "shared/scheduler",
  );
  assert.equal(mirroredCrate("tests/tests/spi_contract.rs"), undefined);
  assert.equal(mirroredCrate("backend/owners/state/src/profile.rs"), undefined);
  assert.equal(mirroredCrate("tests/frontend/app/src/discover.rs"), "frontend/app");
  assert.equal(mirroredCrate("tests/frontend/content-render/tests/document.rs"), "frontend/content-render");
});

void test("a mirrored test is grouped before a dependent one", () => {
  const groups = groupTests(
    ["backend/owners/state/src/profile.rs"],
    [
      "tests/backend/owners/installation/install/src/runtime.rs",
      "tests/backend/owners/state/src/profile/discovery.rs",
      "tests/backend/owners/state/src/javas.rs",
    ],
  );
  assert.deepEqual(groups, [
    {
      module: "state",
      mirrored: true,
      directory: "backend/owners/state/",
      tests: [
        "tests/backend/owners/state/src/javas.rs",
        "tests/backend/owners/state/src/profile/discovery.rs",
      ],
    },
    {
      module: "install",
      mirrored: false,
      directory: "backend/owners/installation/install",
      tests: ["tests/backend/owners/installation/install/src/runtime.rs"],
    },
  ]);
});

void test("a host mirror is grouped with its host crate", () => {
  const groups = groupTests(
    ["host/entry/src/lib.rs"],
    ["tests/host/entry/src/lib.rs"],
  );
  assert.deepEqual(groups, [
    {
      module: "platforms",
      mirrored: true,
      directory: "host/entry/",
      tests: ["tests/host/entry/src/lib.rs"],
    },
  ]);
});

void test("one crate stays one group however deep its tests nest", () => {
  const groups = groupTests(
    ["backend/workers/download/src/lib.rs"],
    [
      "tests/backend/workers/download/src/lib/range_recovery.rs",
      "tests/backend/workers/download/src/lib/range_identity.rs",
      "tests/backend/workers/download/src/streaming.rs",
    ],
  );
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0], {
    module: "domain",
    mirrored: true,
    directory: "backend/workers/download/",
    tests: [
      "tests/backend/workers/download/src/lib/range_identity.rs",
      "tests/backend/workers/download/src/lib/range_recovery.rs",
      "tests/backend/workers/download/src/streaming.rs",
    ],
  });
});

void test("an umbrella crate does not adopt the tests of nested crates", () => {
  const groups = groupTests(
    ["backend/core/src/desktop/java.rs"],
    ["tests/backend/workers/download/src/lib/range_recovery.rs"],
  );
  assert.deepEqual(groups, [
    {
      module: "domain",
      mirrored: false,
      directory: "backend/workers/download",
      tests: ["tests/backend/workers/download/src/lib/range_recovery.rs"],
    },
  ]);
});

void test("a test shared by two changed crates is listed once", () => {
  const groups = groupTests(
    ["backend/owners/state/src/profile.rs", "backend/owners/state/src/settings.rs"],
    ["tests/backend/owners/state/src/profile.rs"],
  );
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0]?.tests, ["tests/backend/owners/state/src/profile.rs"]);
});

void test("only cycles the change touches and the repository owns are reported", () => {
  const cycles = [
    ["backend/owners/state/src/profile.rs", "backend/owners/state/src/javas.rs"],
    ["backend/core/legacy/src/a.rs", "backend/core/legacy/src/b.rs"],
    ["backend/owners/state/src/profile.rs", "target/debug/generated.rs"],
  ];
  assert.deepEqual(touchedCycles(cycles, ["backend/owners/state/src/profile.rs"]), [
    ["backend/owners/state/src/profile.rs", "backend/owners/state/src/javas.rs"],
  ]);
});

void test("counts cover the full change while the listing is capped", () => {
  const files = Array.from(
    { length: CHANGED_LIMIT_PLUS_ONE },
    (_value, index) => `backend/owners/state/src/file${String(index)}.rs`,
  );
  const report = buildReport(input({ changedFiles: files }));
  assert.equal(report.sourceFiles, CHANGED_LIMIT_PLUS_ONE);
  assert.equal(report.changedFiles.length, report.changedFileListingLimit);
});

void test("the cycles list is capped and its truncation is recorded", () => {
  const cycles = Array.from({ length: MAX_LISTED_CYCLES + 1 }, (_value, index) => [
    `backend/owners/state/src/file${String(index)}.rs`,
    "backend/owners/state/src/javas.rs",
  ]);
  const report = buildReport(
    input({ changedFiles: ["backend/owners/state/src/javas.rs"], cycles }),
  );
  assert.equal(report.touchedCycleCount, MAX_LISTED_CYCLES + 1);
  assert.equal(report.touchedCycleFileCount, cycles.length + 1);
  assert.equal(report.cycles.length, MAX_LISTED_CYCLES);
  assert.equal(report.truncatedCycles, true);
});

void test("cycle group membership and file counts do not depend on rotation", () => {
  const files = [
    "backend/owners/state/src/files.rs",
    "backend/owners/state/src/javas.rs",
    "backend/owners/state/src/profile.rs",
  ];
  const original = buildReport(input({ changedFiles: files, cycles: [files] }));
  const rotated = buildReport(input({
    changedFiles: files,
    cycles: [[...files.slice(1), ...files.slice(0, 1)]],
  }));
  assert.deepEqual(rotated.cycles, original.cycles);
  assert.equal(rotated.touchedCycleFileCount, files.length);
});

void test("a change without source files says so instead of implying a clean result", () => {
  const report = buildReport(
    input({ changedFiles: ["CONTRIBUTING.md"], affectedTests: [] }),
  );
  assert.equal(report.sourceFiles, 0);
  assert.match(report.note ?? "", /No changed file is indexed source code/);
});

void test("a partially parsed index is surfaced in the note", () => {
  const report = buildReport(
    input({
      index: {
        fileCount: INDEXED_FILES,
        nodeCount: NODE_COUNT,
        languages: ["rust"],
        filesWithParseErrors: 2,
      },
    }),
  );
  assert.match(report.note ?? "", /2 indexed file\(s\) failed to parse/);
});
