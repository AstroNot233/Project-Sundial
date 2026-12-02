// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Counters for policy files that must not grow with each contribution.
//
// The files are small, flat and owned by this repository, so targeted text
// parsers keep the ratchet dependency-free while still failing closed when a
// new exception, ignore entry or duplicate crate appears.

import { lineAt, stripRust } from "./ratchet-rust.ts";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import { countTopLevelEntries, matchingDelimiter } from "./ratchet-toml.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const EMPTY: MetricValue = { actual: 0, offenders: [] };
const OPENING_BRACKET = "[";
const CLOSING_BRACKET = "]";
const OPENING_BRACE = "{";
const CLOSING_BRACE = "}";
const OPENING_PAREN = "(";
const CLOSING_PAREN = ")";
const NEWLINE = "\n";
const NOT_FOUND = -1;
const UNSAFE_FILE = "tests/tests/unsafe_boundaries.rs";
const PATH_POLICY_FILE = "tests/tests/filesystem_paths/rules.rs";
const ROOT_MANIFEST = "Cargo.toml";
const DENY_FILE = "deny.toml";
const WORKSPACE_LINTS = "workspace.lints";
const EXCEPTION_KEY = "ignore|skip-tree|skip|exceptions|allow-git|allow-registry";
const DENY_KEY_PATTERN = new RegExp(
  String.raw`^\s*(?:"(${EXCEPTION_KEY})"|'(${EXCEPTION_KEY})'|(${EXCEPTION_KEY}))\s*=`,
  "gm",
);
const TOML_KEY = String.raw`(?:"(?:[^"\\]|\\.)*"|'[^']*'|[A-Za-z0-9_-]+(?:\s*\.\s*[A-Za-z0-9_-]+)*)`;
const ALLOW_ENTRY_PATTERN = new RegExp(
  String.raw`^${TOML_KEY}\s*=\s*(?:["']allow["']|\{[^}]*\blevel\s*=\s*["']allow["'][^}]*\})\s*(?:#.*)?$`,
);
const SHEAR_IGNORED_PATTERN =
  /^[ \t]*(?:"ignored"|'ignored'|ignored)\s*=\s*/m;
const CARGO_SHEAR_SECTION =
  /^[ \t]*\[\s*(?:package|workspace)\.metadata\.cargo-shear\s*\][ \t]*(?:#.*)?$/gm;
const NEXT_TABLE = /^[ \t]*\[/gm;
const SECTION_HEADER =
  /^\[\[?\s*([^\]\n]+?)\s*\]\]?\s*(?:#.*)?$/;
const NATIVE_PATTERN = /const\s+NATIVE\s*:\s*&(?:'static\s+)?str\s*=/g;
const CONTAINMENT_PATTERN = /\bmatches!\s*\(\s*\(\s*self\.file\s*,\s*self\.function\.as_deref\(\)\s*,?\s*\)\s*,/g;
const LOADING_COMPARISON = /\bself\.function\.as_deref\(\)\s*==\s*Some\s*\(/g;
const LOADING_MATCH = /\bmatches!\s*\(\s*self\.function\.as_deref\(\)\s*,\s*Some\s*\(/g;

interface LocatedBody {
  readonly body: string;
  readonly offset: number;
}

function arrayBodyAfter(text: string, name: string): LocatedBody | null {
  text = stripRust(text);
  const declaration = text.indexOf(`const ${name}`);
  if (declaration === NOT_FOUND) {
    return null;
  }
  const equals = text.indexOf("=", declaration);
  if (equals === NOT_FOUND) {
    return null;
  }
  const open = text.indexOf(OPENING_BRACKET, equals);
  if (open === NOT_FOUND) {
    return null;
  }
  const close = matchingDelimiter(
    text,
    open,
    OPENING_BRACKET,
    CLOSING_BRACKET,
  );
  if (close === NOT_FOUND) {
    return null;
  }
  return { body: text.slice(open + 1, close), offset: open + 1 };
}

function functionBodyAfter(text: string, name: string): LocatedBody | null {
  const declaration = text.indexOf(`fn ${name}`);
  if (declaration === NOT_FOUND) {
    return null;
  }
  const open = text.indexOf(OPENING_BRACE, declaration);
  if (open === NOT_FOUND) {
    return null;
  }
  const close = matchingDelimiter(text, open, OPENING_BRACE, CLOSING_BRACE);
  if (close === NOT_FOUND) {
    return null;
  }
  return { body: text.slice(open + 1, close), offset: open + 1 };
}

function topLevelTuples(code: string): number[] {
  const offsets: number[] = [];
  let depth = 0;
  let cursor = 0;
  while (cursor < code.length) {
    const char = code.charAt(cursor);
    if (char === OPENING_PAREN) {
      if (depth === 0) {
        offsets.push(cursor);
      }
      depth += 1;
    } else if (char === CLOSING_PAREN) {
      depth = Math.max(0, depth - 1);
    }
    cursor += 1;
  }
  return offsets;
}

interface ArrayTupleCount {
  readonly actual: number;
  readonly lines: readonly number[];
}

function countArrayTuples(text: string, name: string): ArrayTupleCount {
  const located = arrayBodyAfter(text, name);
  if (located === null) {
    return { actual: 0, lines: [] };
  }
  const offsets = topLevelTuples(located.body);
  return {
    actual: offsets.length,
    lines: offsets.map((offset) => lineAt(text, located.offset + offset)),
  };
}

function splitPatterns(code: string, delimiter: string): LocatedBody[] {
  const parts: LocatedBody[] = [];
  let start = 0;
  let cursor = 0;
  while (cursor < code.length) {
    const char = code.charAt(cursor);
    if (char === OPENING_PAREN) {
      const close = matchingDelimiter(code, cursor, OPENING_PAREN, CLOSING_PAREN);
      if (close !== NOT_FOUND) {
        cursor = close + 1;
        continue;
      }
    }
    if (char === delimiter) {
      parts.push({ body: code.slice(start, cursor), offset: start });
      start = cursor + 1;
    }
    cursor += 1;
  }
  parts.push({ body: code.slice(start), offset: start });
  return parts;
}

function patternAlternatives(pattern: string): number {
  return 1 + [...pattern.matchAll(/\|/g)].length;
}

function containmentAlternatives(arm: string): number {
  if (!arm.startsWith(OPENING_PAREN) || !arm.endsWith(CLOSING_PAREN)) {
    return 1;
  }
  return splitPatterns(arm.slice(1, arm.length - 1), ",").reduce(
    (count, field) => count * patternAlternatives(field.body),
    1,
  );
}

function containmentEntries(code: string, text: string): Offender[] {
  const containment = functionBodyAfter(code, "permits_containment");
  if (containment === null) {
    return [];
  }
  return [...containment.body.matchAll(CONTAINMENT_PATTERN)].flatMap((match) => {
    const open = containment.body.indexOf(OPENING_PAREN, match.index);
    const close = matchingDelimiter(
      containment.body, open, OPENING_PAREN, CLOSING_PAREN,
    );
    const start = match.index + match[0].length;
    const pattern = containment.body.slice(start, close).trimEnd().replace(/,$/, "");
    return splitPatterns(pattern, "|").flatMap((part) => {
      const arm = part.body.trim();
      if (arm === "") {
        return [];
      }
      const indent = part.body.length - part.body.trimStart().length;
      const offset = containment.offset + start + part.offset + indent;
      const evidence = { path: UNSAFE_FILE, line: lineAt(text, offset) };
      return Array.from({ length: containmentAlternatives(arm) }, () => evidence);
    });
  });
}

function loadingEntries(code: string, text: string): Offender[] {
  const loading = functionBodyAfter(code, "permits_loading");
  if (loading === null) {
    return [];
  }
  const comparisons = [
    ...loading.body.matchAll(LOADING_COMPARISON),
    ...loading.body.matchAll(LOADING_MATCH),
  ];
  return comparisons.flatMap((match) => {
    const start = match.index + match[0].length;
    const close = matchingDelimiter(
      loading.body, start - 1, OPENING_PAREN, CLOSING_PAREN,
    );
    const evidence = { path: UNSAFE_FILE, line: lineAt(text, loading.offset + match.index) };
    const length = patternAlternatives(loading.body.slice(start, close));
    return Array.from({ length }, () => evidence);
  });
}

/// The permitted unsafe boundaries: exports, native loading and containment.
export function unsafeAllowlistEntries(
  snapshot: RepositorySnapshot,
): MetricValue {
  if (!snapshot.has(UNSAFE_FILE)) {
    return EMPTY;
  }
  const text = snapshot.readText(UNSAFE_FILE);
  const exports = countArrayTuples(text, "EXPORTS");
  const code = stripRust(text);
  const lines = [
    ...exports.lines,
    ...[...code.matchAll(NATIVE_PATTERN)].map((match) => lineAt(text, match.index)),
  ];
  const offenders = [
    ...lines.map((line) => ({ path: UNSAFE_FILE, line })),
    ...loadingEntries(code, text),
    ...containmentEntries(code, text),
  ];
  return { actual: offenders.length, offenders };
}

/// The number of filesystem path policy exceptions.
export function pathPolicyExceptions(
  snapshot: RepositorySnapshot,
): MetricValue {
  if (!snapshot.has(PATH_POLICY_FILE)) {
    return EMPTY;
  }
  const counted = countArrayTuples(
    snapshot.readText(PATH_POLICY_FILE),
    "EXCEPTIONS",
  );
  return {
    actual: counted.actual,
    offenders: counted.lines.map((line) => ({ path: PATH_POLICY_FILE, line })),
  };
}

/// Total entries in every cargo-shear ignored-dependency list.
export function cargoShearIgnoredDeps(
  snapshot: RepositorySnapshot,
): MetricValue {
  let actual = 0;
  const offenders: Offender[] = [];
  for (const file of snapshot.files.filter((name) => name.endsWith("Cargo.toml"))) {
    const result = cargoShearEntries(snapshot, file);
    actual += result.actual;
    offenders.push(...result.offenders);
  }
  return { actual, offenders };
}

function cargoShearEntries(
  snapshot: RepositorySnapshot,
  file: string,
): MetricValue {
  const text = snapshot.readText(file);
  const offenders: Offender[] = [];
  let actual = 0;
  for (const section of text.matchAll(CARGO_SHEAR_SECTION)) {
    const start = section.index;
    NEXT_TABLE.lastIndex = start + section[0].length;
    const next = NEXT_TABLE.exec(text);
    const end = next === null ? text.length : next.index;
    const result = entriesInBlock(text, file, start, end);
    actual += result.actual;
    offenders.push(...result.offenders);
  }
  return { actual, offenders };
}

function entriesInBlock(
  text: string,
  file: string,
  section: number,
  end: number,
): MetricValue {
  const block = text.slice(section, end);
  const ignored = SHEAR_IGNORED_PATTERN.exec(block);
  if (ignored === null) {
    return EMPTY;
  }
  let open = section + ignored.index + ignored[0].length;
  while (open < end && /\s/.test(text.charAt(open))) {
    open += 1;
  }
  if (text.charAt(open) !== OPENING_BRACKET) {
    return EMPTY;
  }
  const close = matchingDelimiter(
    text,
    open,
    OPENING_BRACKET,
    CLOSING_BRACKET,
    true,
  );
  if (close === NOT_FOUND) {
    return EMPTY;
  }
  const actual = countTopLevelEntries(text.slice(open + 1, close));
  if (actual === 0) {
    return EMPTY;
  }
  return {
    actual,
    offenders: [
      { path: file, line: lineAt(text, section + ignored.index) },
    ],
  };
}

/// Entries set to `"allow"` under `[workspace.lints.*]`.
export function workspaceLintAllows(
  snapshot: RepositorySnapshot,
): MetricValue {
  if (!snapshot.has(ROOT_MANIFEST)) {
    return EMPTY;
  }
  const lines = snapshot.readText(ROOT_MANIFEST).split(NEWLINE);
  const offenders: Offender[] = [];
  let section = "";
  for (const [index, line] of lines.entries()) {
    const trimmed = line.trim();
    const header = SECTION_HEADER.exec(trimmed);
    if (header !== null) {
      section = (header[1] ?? "").trim();
      continue;
    }
    if (
      section !== WORKSPACE_LINTS &&
      !section.startsWith(`${WORKSPACE_LINTS}.`)
    ) {
      continue;
    }
    if (ALLOW_ENTRY_PATTERN.test(trimmed)) {
      offenders.push({ path: ROOT_MANIFEST, line: index + 1 });
    }
  }
  return { actual: offenders.length, offenders };
}

/// Entries in deny.toml exception arrays.
export function denyExceptions(snapshot: RepositorySnapshot): MetricValue {
  if (!snapshot.has(DENY_FILE)) {
    return EMPTY;
  }
  const text = snapshot.readText(DENY_FILE);
  const offenders: Offender[] = [];
  let actual = 0;
  for (const match of text.matchAll(DENY_KEY_PATTERN)) {
    let open = match.index + match[0].length;
    while (open < text.length && /\s/.test(text.charAt(open))) {
      open += 1;
    }
    if (text.charAt(open) !== OPENING_BRACKET) {
      continue;
    }
    const close = matchingDelimiter(
      text,
      open,
      OPENING_BRACKET,
      CLOSING_BRACKET,
      true,
    );
    if (close === NOT_FOUND) {
      continue;
    }
    const entries = countTopLevelEntries(text.slice(open + 1, close));
    if (entries > 0) {
      actual += entries;
      offenders.push({ path: DENY_FILE, line: lineAt(text, match.index) });
    }
  }
  return { actual, offenders };
}
