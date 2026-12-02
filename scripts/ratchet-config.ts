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
const EXCEPTION_KEY = "ignore|skip-tree|skip|exceptions|allow-git";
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
const SOME_TOKEN = /\bSome\b/g;
const MATCHES_MACRO = /\bmatches!\s*/g;
const QUOTED_IDENTIFIER = /"([A-Za-z_][A-Za-z0-9_]*)"/g;
const WILDCARD = /(^|[^A-Za-z0-9_$])(_|\.\.\.?)(?![A-Za-z0-9_$])/g;
const SPACE = " ";

interface LocatedBody {
  readonly body: string;
  readonly offset: number;
}

function arrayBodyAfter(text: string, name: string): LocatedBody | null {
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

function topLevelTuples(body: string): number[] {
  const code = stripRust(body);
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

function countContainmentSome(
  text: string,
  body: string,
  code: string,
  offset: number,
  from: number,
  to: number,
): MetricValue {
  const offenders: Offender[] = [];
  let actual = 0;
  const visible = code.slice(from, to).split("");
  for (const match of visible.join("").matchAll(SOME_TOKEN)) {
    const bodyIndex = from + match.index;
    const open = code.indexOf(OPENING_PAREN, bodyIndex + match[0].length);
    const close =
      open === NOT_FOUND
        ? NOT_FOUND
        : matchingDelimiter(code, open, OPENING_PAREN, CLOSING_PAREN);
    if (close === NOT_FOUND) {
      continue;
    }
    const names = [
      ...body.slice(open + 1, close).matchAll(QUOTED_IDENTIFIER),
    ];
    actual += Math.max(names.length, 1);
    offenders.push({
      path: UNSAFE_FILE,
      line: lineAt(text, offset + bodyIndex),
    });
    for (let index = match.index; index <= close - from; index += 1) {
      visible[index] = SPACE;
    }
  }
  for (const match of visible.join("").matchAll(WILDCARD)) {
    actual += 1;
    offenders.push({
      path: UNSAFE_FILE,
      line: lineAt(
        text,
        offset + from + match.index + (match[1] ?? "").length,
      ),
    });
  }
  return { actual, offenders };
}

/// The permitted unsafe boundaries: exports, native loading and containment.
export function unsafeAllowlistEntries(
  snapshot: RepositorySnapshot,
): MetricValue {
  if (!snapshot.has(UNSAFE_FILE)) {
    return EMPTY;
  }
  const text = snapshot.readText(UNSAFE_FILE);
  const offenders: Offender[] = [];
  let actual = 0;
  const exports = countArrayTuples(text, "EXPORTS");
  actual += exports.actual;
  offenders.push(
    ...exports.lines.map((line) => ({ path: UNSAFE_FILE, line })),
  );
  const code = stripRust(text);
  for (const match of code.matchAll(NATIVE_PATTERN)) {
    actual += 1;
    offenders.push({ path: UNSAFE_FILE, line: lineAt(text, match.index) });
  }
  const containment = functionBodyAfter(text, "permits_containment");
  if (containment !== null) {
    const code = stripRust(containment.body);
    for (const macro of code.matchAll(MATCHES_MACRO)) {
      const open = code.indexOf(OPENING_PAREN, macro.index + macro[0].length);
      if (open === NOT_FOUND) {
        continue;
      }
      const close = matchingDelimiter(code, open, OPENING_PAREN, CLOSING_PAREN);
      if (close === NOT_FOUND) {
        continue;
      }
      const counted = countContainmentSome(
        text,
        containment.body,
        code,
        containment.offset,
        open + 1,
        close,
      );
      actual += counted.actual;
      offenders.push(...counted.offenders);
    }
  }
  return { actual, offenders };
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
