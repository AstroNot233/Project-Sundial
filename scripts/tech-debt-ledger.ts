// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { parse } from "smol-toml";
import { METRIC_DEFINITIONS } from "./ratchet-metrics.ts";
import type { Direction } from "./ratchet-types.ts";

export const LEDGER_PATH = "docs/tech-debt-ledger.toml";
const HOURS_IN_DAY = 24;
const MINUTES_IN_HOUR = 60;
const SECONDS_IN_MINUTE = 60;
const MS_IN_SECOND = 1000;
const WEEK_PATTERN = /^(\d{4})-W(0[1-9]|[1-4]\d|5[0-3])$/;
const MONTH_JANUARY = 0;
const ISO_ANCHOR_DAY = 4;
const DAYS_IN_WEEK = 7;
const WEEK_MS = DAYS_IN_WEEK * HOURS_IN_DAY * MINUTES_IN_HOUR * SECONDS_IN_MINUTE * MS_IN_SECOND;
const YEAR_DIGITS = 4;
const WEEK_DIGITS = 2;

export const DIRECTIONS: ReadonlyMap<string, Direction> = new Map(
  METRIC_DEFINITIONS.map(({ name, direction }) => [name, direction]),
);

const AGGREGATES: Readonly<Record<string, string>> = {
  allow_expect_prod: "allow_expect_total",
  allow_expect_test: "allow_expect_total",
  expect_total: "allow_expect_total",
  unsafe_attributes: "unsafe_code_tokens",
  unsafe_blocks: "unsafe_code_tokens",
  unsafe_fn_impl_trait: "unsafe_code_tokens",
  prod_unwrap: "panic_family_total",
  prod_expect: "panic_family_total",
  prod_panic: "panic_family_total",
  prod_todo: "panic_family_total",
  prod_unimplemented: "panic_family_total",
  files_over_500: "files_at_or_above_400",
  files_at_or_above_480: "files_at_or_above_400",
  files_at_or_above_450: "files_at_or_above_400",
  duplicate_extra_versions: "duplicate_crate_names",
  policy_test_count: "rust_test_count",
  frontend_test_count: "rust_test_count",
  ui_component_test_count: "rust_test_count",
};

export function aggregate(metric: string): string {
  return AGGREGATES[metric] ?? metric;
}

function monday(date: Date): Date {
  const result = new Date(date);
  result.setUTCHours(0, 0, 0, 0);
  const daysSinceMonday = (result.getUTCDay() + DAYS_IN_WEEK - 1) % DAYS_IN_WEEK;
  result.setUTCDate(result.getUTCDate() - daysSinceMonday);
  return result;
}

function firstMonday(year: number): Date {
  const anchor = new Date(0);
  anchor.setUTCFullYear(year, MONTH_JANUARY, ISO_ANCHOR_DAY);
  return monday(anchor);
}

export function isoWeek(date: Date): string {
  const start = monday(date);
  const thursday = new Date(start);
  thursday.setUTCDate(start.getUTCDate() + ISO_ANCHOR_DAY - 1);
  const year = thursday.getUTCFullYear();
  const week = (start.getTime() - firstMonday(year).getTime()) / WEEK_MS + 1;
  return `${String(year).padStart(YEAR_DIGITS, "0")}-W${String(week).padStart(WEEK_DIGITS, "0")}`;
}

function startOfWeek(week: string): Date {
  const parts = WEEK_PATTERN.exec(week);
  if (parts === null) {
    throw new Error(`Invalid UTC ISO week ${week}`);
  }
  const date = new Date(firstMonday(Number(parts[1])).getTime() + (Number(parts[2]) - 1) * WEEK_MS);
  if (isoWeek(date) !== week) {
    throw new Error(`Invalid UTC ISO week ${week}`);
  }
  return date;
}

export function adjacentWeek(week: string, direction: "previous" | "next"): string {
  const date = startOfWeek(week).getTime();
  return isoWeek(new Date(direction === "previous" ? date - WEEK_MS : date + WEEK_MS));
}

interface EntryFields {
  readonly id: string;
  readonly kind: string;
  readonly metric: string;
  readonly openedWeek: string;
  readonly author: string;
  readonly issue: string;
  readonly severity: number;
  readonly effort: number;
}

export interface OpenEntry extends EntryFields {
  readonly status: "open";
}

export interface ClosedEntry extends EntryFields {
  readonly status: "closed";
  readonly before: number;
  readonly after: number;
  readonly closedWeek: string;
  readonly settlesWeek?: string;
  readonly verifiedBy: string;
  readonly evidence: string;
}

export interface Pause {
  readonly week: string;
  readonly approvedWeek: string;
  readonly approvedBy: string;
  readonly reason: string;
}

export interface Exemption {
  readonly pr: number;
  readonly week: string;
  readonly label: "hotfix" | "debt-exempt";
  readonly approvedBy: string;
  readonly reason: string;
  readonly incident?: string;
}

export interface Ledger {
  readonly startWeek: string;
  readonly entries: readonly (OpenEntry | ClosedEntry)[];
  readonly pauses: readonly Pause[];
  readonly exemptions: readonly Exemption[];
}

type Table = Record<string, unknown>;

function table(value: unknown): Table {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("Expected a TOML table");
  }
  return Object.fromEntries(Object.entries(value));
}

function fields(row: Table, keys: readonly string[]): void {
  for (const key of Object.keys(row)) {
    if (!keys.includes(key)) {
      throw new Error(`Unknown ledger field ${key}`);
    }
  }
}

function rows(row: Table, key: string): Table[] {
  const value = row[key] ?? [];
  if (!Array.isArray(value)) {
    throw new Error(`${key} must be an array of tables`);
  }
  return value.map(table);
}

function string(row: Table, key: string, pattern = /^\S(?:[^\r\n]*\S)?$/): string {
  const value = row[key];
  if (typeof value !== "string" || !pattern.test(value)) {
    throw new Error(`Invalid or missing ${key}`);
  }
  return value;
}

function integer(row: Table, key: string, minimum: number): number {
  const value = row[key];
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < minimum) {
    throw new Error(`Invalid or missing ${key}`);
  }
  return value;
}

function week(row: Table, key: string): string {
  const value = string(row, key, WEEK_PATTERN);
  startOfWeek(value);
  return value;
}

const GITHUB_LOGIN = /^[a-z\d](?:[a-z\d-]*[a-z\d])?$/i;
const ISSUE = /^[A-Z][A-Z\d]*-[1-9]\d*$/;
const EVIDENCE = /^[^:\\\p{Cc}]+:[1-9]\d*$/u;
const ENTRY_FIELDS = ["id", "kind", "metric", "opened_week", "author", "issue", "severity", "effort", "status"];
const CLOSURE_FIELDS = ["before", "after", "closed_week", "settles_week", "verified_by", "evidence"];

function parseEntry(row: Table): OpenEntry | ClosedEntry {
  const status = string(row, "status", /^(open|closed)$/);
  fields(row, status === "open" ? ENTRY_FIELDS : [...ENTRY_FIELDS, ...CLOSURE_FIELDS]);
  const metric = string(row, "metric");
  if (!DIRECTIONS.has(metric)) {
    throw new Error(`Unknown measured ratchet metric ${metric}`);
  }
  const common = {
    id: string(row, "id", /^TD-\d+$/),
    kind: string(row, "kind", /^[a-z][a-z-]*$/),
    metric,
    openedWeek: week(row, "opened_week"),
    author: string(row, "author", GITHUB_LOGIN).toLowerCase(),
    issue: string(row, "issue", ISSUE),
    severity: integer(row, "severity", 1),
    effort: integer(row, "effort", 1),
  };
  if (status === "open") {
    return { ...common, status };
  }
  const closure = {
    ...common,
    status: "closed" as const,
    before: integer(row, "before", 0),
    after: integer(row, "after", 0),
    closedWeek: week(row, "closed_week"),
    verifiedBy: string(row, "verified_by", GITHUB_LOGIN).toLowerCase(),
    evidence: string(row, "evidence", EVIDENCE),
  };
  if (closure.closedWeek <= common.openedWeek || closure.verifiedBy === common.author) {
    throw new Error(`${common.id} needs a later closing week and a separate reviewer`);
  }
  if (movement(metric, closure.before, closure.after) < 1) {
    throw new Error(`${common.id} needs a ratchet improvement`);
  }
  return row.settles_week === undefined
    ? closure
    : { ...closure, settlesWeek: week(row, "settles_week") };
}

function parsePause(row: Table): Pause {
  fields(row, ["week", "approved_week", "approved_by", "reason"]);
  const pause = {
    week: week(row, "week"), approvedWeek: week(row, "approved_week"),
    approvedBy: string(row, "approved_by", GITHUB_LOGIN).toLowerCase(),
    reason: string(row, "reason"),
  };
  if (pause.approvedWeek >= pause.week) {
    throw new Error(`Pause for ${pause.week} requires advance approval`);
  }
  return pause;
}

function parseExemption(row: Table): Exemption {
  fields(row, ["pr", "week", "label", "approved_by", "reason", "incident"]);
  const label = string(row, "label");
  if (label !== "hotfix" && label !== "debt-exempt") {
    throw new Error(`Unknown debt exemption label ${label}`);
  }
  const exemption = {
    pr: integer(row, "pr", 1), week: week(row, "week"), label,
    approvedBy: string(row, "approved_by", GITHUB_LOGIN).toLowerCase(),
    reason: string(row, "reason"),
  } as const;
  return label === "hotfix"
    ? { ...exemption, incident: string(row, "incident", /^https:\/\/[^\s/]+\/\S+$/) }
    : exemption;
}

function distinct<T>(values: readonly T[], key: (value: T) => string | number): readonly T[] {
  const seen = new Set<string | number>();
  for (const value of values) {
    const identity = key(value);
    if (seen.has(identity)) {
      throw new Error(`Duplicate ledger record ${String(identity)}`);
    }
    seen.add(identity);
  }
  return values;
}

export function parseLedger(text: string): Ledger {
  const root = table(parse(text));
  fields(root, ["schema_version", "enforcement_start_week", "entry", "pause", "exemption"]);
  if (root.schema_version !== 1) {
    throw new Error("Unsupported debt ledger schema_version");
  }
  return {
    startWeek: week(root, "enforcement_start_week"),
    entries: distinct(rows(root, "entry").map(parseEntry), ({ id }) => id),
    pauses: distinct(rows(root, "pause").map(parsePause), ({ week: pausedWeek }) => pausedWeek),
    exemptions: distinct(rows(root, "exemption").map(parseExemption), ({ pr }) => pr),
  };
}

export function movement(metric: string, before: number, after: number): number {
  return DIRECTIONS.get(metric) === "floor" ? after - before : before - after;
}
