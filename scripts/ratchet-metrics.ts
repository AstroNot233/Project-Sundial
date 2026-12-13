// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// The ratchet metric catalogue.
//
// Every metric is defined once here, together with the rule a developer sees
// from `ratchet:check --explain`. Counting primitives live in ratchet-counters.

import { MAX_LINES } from "./check-file-length.ts";
import {
  cargoShearIgnoredDeps,
  denyExceptions,
  pathPolicyExceptions,
  unsafeAllowlistEntries,
} from "./ratchet-config.ts";
import { cargoLintInheritanceExceptions, workspaceLintAllows } from "./ratchet-lints.ts";
import { duplicateCrates } from "./ratchet-lockfile.ts";
import {
  ALLOW_EXPECT,
  COMPAT_ATTRIBUTE,
  DESLOP_FILE,
  EXPECT_ATTRIBUTE,
  EXPECT_CALL,
  FILE_THRESHOLD_400,
  FILE_THRESHOLD_450,
  FILE_THRESHOLD_480,
  IGNORE_ATTRIBUTE,
  PANIC_CALL,
  TEST_ATTRIBUTE,
  TODO_CALL,
  UNIMPLEMENTED_CALL,
  UNREACHABLE_CALL,
  UNSAFE_ATTRIBUTE,
  UNSAFE_BLOCK,
  UNSAFE_SIGNATURE,
  UNSAFE_TOKEN,
  UNWRAP_CALL,
  allRust,
  filesAtLeast,
  filesOver,
  nonCommentLines,
  panicFamily,
  productMetric,
  rustTestsUnder,
  scanMetric,
  testRust,
  todoMarkers,
} from "./ratchet-counters.ts";
import { productionRustFiles } from "./ratchet-snapshot.ts";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import { typeScriptMetric } from "./ratchet-typescript.ts";
import type { Direction, MetricValue } from "./ratchet-types.ts";

export const SCHEMA_VERSION = 1;
export const COUNTER_VERSION = 15;

export interface MetricDefinition {
  readonly name: string;
  readonly direction: Direction;
  readonly rule: string;
  readonly compute: (snapshot: RepositorySnapshot) => MetricValue;
}

function metric(
  name: string,
  direction: Direction,
  rule: string,
  compute: (snapshot: RepositorySnapshot) => MetricValue,
): MetricDefinition {
  return { name, direction, rule, compute };
}

export const METRIC_DEFINITIONS: readonly MetricDefinition[] = [
  metric(
    "allow_expect_total",
    "ceiling",
    "Raw `#[allow]` and `#[expect]` attributes in tracked Rust files.",
    scanMetric(allRust, ALLOW_EXPECT, false),
  ),
  metric(
    "allow_expect_prod",
    "ceiling",
    "The same attributes outside `tests/`.",
    scanMetric(productionRustFiles, ALLOW_EXPECT, false),
  ),
  metric(
    "allow_expect_test",
    "ceiling",
    "The same attributes under `tests/`.",
    scanMetric(testRust, ALLOW_EXPECT, false),
  ),
  metric(
    "expect_total",
    "ceiling",
    "Raw `#[expect]` attributes; the repository currently allows none.",
    scanMetric(allRust, EXPECT_ATTRIBUTE, false),
  ),
  metric(
    "compat_branches",
    "ceiling",
    "Code-only `#[compat(...)]` compatibility branch markers in production Rust.",
    productMetric(COMPAT_ATTRIBUTE),
  ),
  metric(
    "unsafe_code_tokens",
    "ceiling",
    "Code-only `unsafe` tokens in production Rust.",
    productMetric(UNSAFE_TOKEN),
  ),
  metric(
    "unsafe_attributes",
    "ceiling",
    "Code-only `#[unsafe(...)]` attributes in production Rust.",
    productMetric(UNSAFE_ATTRIBUTE),
  ),
  metric(
    "unsafe_blocks",
    "ceiling",
    "Code-only `unsafe` blocks in production Rust.",
    productMetric(UNSAFE_BLOCK),
  ),
  metric(
    "unsafe_fn_impl_trait",
    "ceiling",
    "Unsafe functions, impls, traits and extern blocks in production Rust.",
    productMetric(UNSAFE_SIGNATURE),
  ),
  metric(
    "unsafe_allowlist_entries",
    "ceiling",
    "Exports, native loading and containment entries in the unsafe allowlist.",
    unsafeAllowlistEntries,
  ),
  metric(
    "deslop_allow_entries",
    "ceiling",
    "Non-comment entries in `.deslop-please.allow`.",
    (snapshot) => nonCommentLines(snapshot, DESLOP_FILE),
  ),
  metric(
    "path_policy_exceptions",
    "ceiling",
    "Tuples in the filesystem path policy `EXCEPTIONS` list.",
    pathPolicyExceptions,
  ),
  metric(
    "cargo_shear_ignored_deps",
    "ceiling",
    "Entries across every cargo-shear `ignored` list.",
    cargoShearIgnoredDeps,
  ),
  metric(
    "workspace_lint_allows",
    "ceiling",
    "Entries set to allow in workspace or package Cargo lint tables.",
    workspaceLintAllows,
  ),
  metric(
    "cargo_lint_inheritance_exceptions",
    "ceiling",
    "Cargo packages that do not inherit the workspace lint policy.",
    cargoLintInheritanceExceptions,
  ),
  metric(
    "deny_exceptions",
    "ceiling",
    "Entries in deny.toml ignore, skip, skip-tree, allow-git and exception arrays.",
    denyExceptions,
  ),
  metric(
    "prod_unwrap",
    "ceiling",
    "Code-only `.unwrap()` calls in production Rust.",
    productMetric(UNWRAP_CALL),
  ),
  metric(
    "prod_expect",
    "ceiling",
    "Code-only `.expect()` calls in production Rust.",
    productMetric(EXPECT_CALL),
  ),
  metric(
    "prod_panic",
    "ceiling",
    "Code-only panic macro calls in production Rust.",
    productMetric(PANIC_CALL),
  ),
  metric(
    "prod_todo",
    "ceiling",
    "Code-only todo macro calls in production Rust.",
    productMetric(TODO_CALL),
  ),
  metric(
    "prod_unimplemented",
    "ceiling",
    "Code-only unimplemented macro calls in production Rust.",
    productMetric(UNIMPLEMENTED_CALL),
  ),
  metric(
    "panic_family_total",
    "ceiling",
    "Sum of unwrap, expect, panic, todo and unimplemented production calls.",
    panicFamily,
  ),
  metric(
    "prod_unreachable",
    "ceiling",
    "Code-only unreachable macro calls in production Rust.",
    productMetric(UNREACHABLE_CALL),
  ),
  metric(
    "ignored_tests",
    "ceiling",
    "Raw Rust ignore attributes across the repository.",
    scanMetric(allRust, IGNORE_ATTRIBUTE, false),
  ),
  metric(
    "todo_markers",
    "ceiling",
    "Debt marker words in tracked text; vendored skills and lockfiles are excluded.",
    todoMarkers,
  ),
  metric(
    "files_at_or_above_400",
    "ceiling",
    "Code files of at least 400 physical lines.",
    (snapshot) => filesAtLeast(snapshot, FILE_THRESHOLD_400),
  ),
  metric(
    "files_at_or_above_450",
    "ceiling",
    "Code files of at least 450 physical lines.",
    (snapshot) => filesAtLeast(snapshot, FILE_THRESHOLD_450),
  ),
  metric(
    "files_at_or_above_480",
    "ceiling",
    "Code files of at least 480 physical lines.",
    (snapshot) => filesAtLeast(snapshot, FILE_THRESHOLD_480),
  ),
  metric(
    "files_over_500",
    "ceiling",
    "Code files above the shared maximum line count.",
    (snapshot) => filesOver(snapshot, MAX_LINES),
  ),
  metric(
    "duplicate_crate_names",
    "ceiling",
    "Cargo.lock package names resolved to more than one version.",
    (snapshot) => duplicateCrates(snapshot).names,
  ),
  metric(
    "duplicate_extra_versions",
    "ceiling",
    "Extra Cargo.lock package versions beyond the first per name.",
    (snapshot) => duplicateCrates(snapshot).extras,
  ),
  metric(
    "ts_eslint_disable",
    "ceiling",
    "ESLint disable directives and inline rule overrides in tracked TypeScript and JavaScript.",
    typeScriptMetric("ts_eslint_disable"),
  ),
  metric(
    "ts_expect_error",
    "ceiling",
    "TypeScript expect-error suppressions in tracked sources.",
    typeScriptMetric("ts_expect_error"),
  ),
  metric(
    "ts_ignore",
    "ceiling",
    "TypeScript ignore suppressions in tracked sources.",
    typeScriptMetric("ts_ignore"),
  ),
  metric(
    "ts_any",
    "ceiling",
    "Explicit any uses in tracked TypeScript types and assertions.",
    typeScriptMetric("ts_any"),
  ),
  metric(
    "rust_test_count",
    "floor",
    "Code-only Rust test attributes across tracked source and test files.",
    scanMetric(allRust, TEST_ATTRIBUTE, true),
  ),
  metric(
    "node_test_count",
    "floor",
    "Calls to imported Node test functions in scripts and their mirrored tests directory.",
    typeScriptMetric("node_test_count"),
  ),
  metric(
    "policy_test_count",
    "floor",
    "Code-only Rust test attributes under `tests/tests/`.",
    (snapshot) => rustTestsUnder(snapshot, "tests/tests/"),
  ),
  metric(
    "frontend_test_count",
    "floor",
    "Code-only Rust test attributes in the frontend app and Lab suites.",
    (snapshot) => rustTestsUnder(snapshot, "tests/frontend/app/", "tests/frontend/lab/"),
  ),
  metric(
    "ui_component_test_count",
    "floor",
    "Code-only Rust test attributes under `tests/frontend/content-render/`.",
    (snapshot) => rustTestsUnder(snapshot, "tests/frontend/content-render/"),
  ),
];

export const COVERAGE_METRICS = [
  "coverage_overall",
  "coverage_event",
  "coverage_storage",
  "coverage_storage_layout",
  "coverage_state",
  "coverage_core",
  "coverage_worker",
  "coverage_observability",
  "coverage_install",
  "coverage_launch",
  "coverage_accounts",
  "coverage_download_engine",
  "coverage_install_runtime",
  "coverage_network",
  "coverage_content_catalog",
  "coverage_frontend",
  "coverage_ui",
] as const;

/// Whether a metric is a floor that must not shrink.
export function isFloorMetric(name: string): boolean {
  return METRIC_DEFINITIONS.some(
    (definition) => definition.name === name && definition.direction === "floor",
  );
}

export const COVERAGE_RULE =
  "Line-coverage floor; reported as unmeasured until the coverage workflow supplies a report.";

/// Computed values for every non-coverage metric.
export function computeMetrics(
  snapshot: RepositorySnapshot,
): ReadonlyMap<string, MetricValue> {
  return new Map(
    METRIC_DEFINITIONS.map((definition) => [
      definition.name,
      definition.compute(snapshot),
    ]),
  );
}
