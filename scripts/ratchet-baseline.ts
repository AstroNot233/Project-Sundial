// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// In-place editing of the flat ratchet baseline.
//
// A TOML serialiser would drop the comments that explain each metric and make
// the baseline review harder. The file is deliberately flat, so rewriting only
// the numeric value keeps SPDX headers, comments and key ordering intact.

import { COUNTER_VERSION, COVERAGE_METRICS, METRIC_DEFINITIONS } from "./ratchet-metrics.ts";

const NEWLINE = "\n";
const EMPTY = "";
const COMMENT = "#";
const EQUALS = "=";
const QUOTE = '"';
const BACKSLASH = "\\";
const LINE_PATTERN = /^(\s*)([A-Za-z0-9_]+)(\s*=\s*)(.*)$/;
const INTEGER_PATTERN = /^\d+$/;
const QUOTE_PAIR_LENGTH = 2;
const METRIC_KEYS = new Set([
  ...METRIC_DEFINITIONS.map(({ name }) => name),
  ...COVERAGE_METRICS,
]);

/// The parsed baseline manifest.
export interface Baseline {
  readonly schemaVersion: number;
  readonly counterVersion: number;
  readonly measuredAt: string;
  readonly coverageMeasured: boolean;
  readonly numbers: ReadonlyMap<string, number>;
}

/// One changed baseline value, for the update preview.
export interface BaselineChange {
  readonly key: string;
  readonly before: string;
  readonly after: string;
}

export interface BaselineRewrite {
  readonly text: string;
  readonly changes: readonly BaselineChange[];
}

/// True when no metric or counter version differs from the baseline.
export function isBaselineCurrent(
  baseline: Baseline,
  values: ReadonlyMap<string, number>,
): boolean {
  const metricsChanged = METRIC_DEFINITIONS.some(
    (definition) =>
      baseline.numbers.get(definition.name) !== values.get(definition.name),
  );
  return !metricsChanged && baseline.counterVersion === COUNTER_VERSION;
}

interface LineEntry {
  readonly key: string;
  readonly value: string;
  readonly line: number;
}

interface ValueParts {
  readonly value: string;
  readonly suffix: string;
}

/// Split a raw value from an optional trailing TOML comment.
///
/// The line pattern consumes whitespace around `=`, so `raw` starts at the
/// value. Quotes and escapes are tracked so `#` inside a string is not a
/// comment. The suffix retains the exact whitespace and comment text.
function splitValue(raw: string): ValueParts {
  let quoted = false;
  let escaped = false;
  for (let index = 0; index < raw.length; index += 1) {
    const char = raw.charAt(index);
    if (escaped) {
      escaped = false;
      continue;
    }
    if (quoted && char === BACKSLASH) {
      escaped = true;
      continue;
    }
    if (char === QUOTE) {
      quoted = !quoted;
      continue;
    }
    if (char === COMMENT && !quoted) {
      const body = raw.slice(0, index);
      const value = body.trim();
      return { value, suffix: body.slice(value.length) + raw.slice(index) };
    }
  }
  const value = raw.trim();
  return { value, suffix: raw.slice(value.length) };
}

function entries(text: string): LineEntry[] {
  const parsed: LineEntry[] = [];
  const lines = text.split(NEWLINE);
  for (const [index, line] of lines.entries()) {
    const trimmed = line.trim();
    if (trimmed === EMPTY || trimmed.startsWith(COMMENT)) {
      continue;
    }
    const match = LINE_PATTERN.exec(line);
    if (match === null) {
      throw new Error(
        `tests/ci-ratchet.toml:${String(index + 1)}: unsupported line ${trimmed}`,
      );
    }
    parsed.push({
      key: match[2] ?? EMPTY,
      value: splitValue(match[4] ?? EMPTY).value,
      line: index + 1,
    });
  }
  return parsed;
}

function parseInteger(value: string, key: string, line: number): number {
  if (!INTEGER_PATTERN.test(value)) {
    throw new Error(
      `tests/ci-ratchet.toml:${String(line)}: ${key} must be an integer`,
    );
  }
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed)) {
    throw new Error(
      `tests/ci-ratchet.toml:${String(line)}: ${key} is out of range`,
    );
  }
  return parsed;
}

function parseString(value: string, key: string, line: number): string {
  if (
    value.length < QUOTE_PAIR_LENGTH ||
    !value.startsWith(QUOTE) ||
    !value.endsWith(QUOTE)
  ) {
    throw new Error(
      `tests/ci-ratchet.toml:${String(line)}: ${key} must be quoted`,
    );
  }
  return value.slice(1, value.length - 1);
}

function parseBoolean(value: string, key: string, line: number): boolean {
  if (value === "true") {
    return true;
  }
  if (value === "false") {
    return false;
  }
  throw new Error(
    `tests/ci-ratchet.toml:${String(line)}: ${key} must be true or false`,
  );
}

/// Parse `tests/ci-ratchet.toml`, rejecting duplicate and malformed keys.
export function parseBaseline(text: string): Baseline {
  const numbers = new Map<string, number>();
  const seen = new Set<string>();
  let schemaVersion: number | undefined;
  let counterVersion: number | undefined;
  let measuredAt: string | undefined;
  let coverageMeasured: boolean | undefined;
  for (const entry of entries(text)) {
    if (seen.has(entry.key)) {
      throw new Error(
        `tests/ci-ratchet.toml:${String(entry.line)}: duplicate key ${entry.key}`,
      );
    }
    seen.add(entry.key);
    switch (entry.key) {
      case "schema_version":
        schemaVersion = parseInteger(entry.value, entry.key, entry.line);
        break;
      case "counter_version":
        counterVersion = parseInteger(entry.value, entry.key, entry.line);
        break;
      case "measured_at":
        measuredAt = parseString(entry.value, entry.key, entry.line);
        break;
      case "coverage_measured":
        coverageMeasured = parseBoolean(entry.value, entry.key, entry.line);
        break;
      default:
        if (!METRIC_KEYS.has(entry.key)) {
          throw new Error(`tests/ci-ratchet.toml:${String(entry.line)}: unknown metric ${entry.key}`);
        }
        numbers.set(
          entry.key,
          parseInteger(entry.value, entry.key, entry.line),
        );
        break;
    }
  }
  if (
    schemaVersion === undefined ||
    counterVersion === undefined ||
    measuredAt === undefined ||
    coverageMeasured === undefined
  ) {
    throw new Error(
      "tests/ci-ratchet.toml: schema_version, counter_version, measured_at and coverage_measured are required",
    );
  }
  return {
    schemaVersion,
    counterVersion,
    measuredAt,
    coverageMeasured,
    numbers,
  };
}

/// Rewrite measured values while preserving every other byte of the file.
export function rewriteBaseline(
  text: string,
  values: ReadonlyMap<string, number>,
  measuredAt: string,
  counterVersion: number,
): BaselineRewrite {
  const seen = new Set<string>();
  const changes: BaselineChange[] = [];
  const lines = text.split(NEWLINE).map((line) => {
    const entry = LINE_PATTERN.exec(line);
    if (entry === null) {
      return line;
    }
    const key = entry[2] ?? EMPTY;
    if (seen.has(key)) {
      throw new Error(`tests/ci-ratchet.toml: duplicate key ${key}`);
    }
    seen.add(key);
    let next: string | null = null;
    if (key === "measured_at") {
      next = `${QUOTE}${measuredAt}${QUOTE}`;
    } else if (key === "counter_version") {
      next = String(counterVersion);
    } else if (values.has(key)) {
      next = String(values.get(key));
    }
    if (next === null) {
      return line;
    }
    const parts = splitValue(entry[4] ?? EMPTY);
    if (parts.value === next) {
      return line;
    }
    changes.push({ key, before: parts.value, after: next });
    return `${entry[1] ?? EMPTY}${key}${entry[3] ?? EQUALS}${next}${parts.suffix}`;
  });
  const missing = [...values.keys()].filter((key) => !seen.has(key));
  if (missing.length > 0) {
    throw new Error(
      `tests/ci-ratchet.toml: missing metric keys: ${missing.join(", ")}`,
    );
  }
  return { text: lines.join(NEWLINE), changes };
}
