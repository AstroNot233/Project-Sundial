// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Counters for policy files that must not grow with each contribution.
//
// The files are small, flat and owned by this repository, so targeted text
// parsers keep the ratchet dependency-free while still failing closed when a
// new exception, ignore entry or duplicate crate appears.

import { lineAt, stripRust } from "./ratchet-rust.ts";
import { compareUtf16 } from "./ratchet-snapshot.ts";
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
const MIDPOINT_DIVISOR = 2;
const UNSAFE_FILE = "tests/tests/unsafe_boundaries.rs";
const PATH_POLICY_FILE = "tests/tests/filesystem_paths/rules.rs";
const ROOT_MANIFEST = "Cargo.toml";
const LOCKFILE = "Cargo.lock";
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
  /^[ \t]*(?:"ignored"|'ignored'|ignored)\s*=\s*\[([^\]]*)\]/m;
const CARGO_SHEAR_SECTION =
  /^[ \t]*\[\s*(?:package|workspace)\.metadata\.cargo-shear\s*\][ \t]*(?:#.*)?$/gm;
const NEXT_TABLE = /^[ \t]*\[/gm;
const SECTION_HEADER =
  /^\[\[?\s*([^\]\n]+?)\s*\]\]?\s*(?:#.*)?$/;
const NATIVE_PATTERN = /const\s+NATIVE\s*:\s*&(?:'static\s+)?str\s*=/g;
const SOME_TOKEN = /\bSome\b/g;
const SOME_CALL = /^Some\s*\(([^)]*)\)/;
const QUOTED_IDENTIFIER = /"([A-Za-z_][A-Za-z0-9_]*)"/g;
const DUPLICATE_CRATES = new WeakMap<RepositorySnapshot, DuplicateCrates>();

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
    for (const match of code.matchAll(SOME_TOKEN)) {
      const call = SOME_CALL.exec(containment.body.slice(match.index));
      if (call === null) {
        continue;
      }
      const names = [...(call[1] ?? "").matchAll(QUOTED_IDENTIFIER)];
      actual += names.length;
      offenders.push({
        path: UNSAFE_FILE,
        line: lineAt(text, containment.offset + match.index),
      });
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
  const body = ignored[1] ?? "";
  const actual = countTopLevelEntries(body);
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
    if (!section.startsWith(WORKSPACE_LINTS)) {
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

export interface DuplicateCrates {
  readonly names: MetricValue;
  readonly extras: MetricValue;
}

function lineOffsets(text: string): number[] {
  const offsets = [0];
  for (let index = 0; index < text.length; index += 1) {
    if (text.charAt(index) === NEWLINE) {
      offsets.push(index + 1);
    }
  }
  return offsets;
}

function lineNumberAt(offsets: readonly number[], index: number): number {
  let low = 0;
  let high = offsets.length - 1;
  while (low <= high) {
    const middle = Math.floor((low + high) / MIDPOINT_DIVISOR);
    if ((offsets[middle] ?? 0) <= index) {
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return low;
}

/// Crate names resolved to more than one version in Cargo.lock.
export function duplicateCrates(snapshot: RepositorySnapshot): DuplicateCrates {
  const cached = DUPLICATE_CRATES.get(snapshot);
  if (cached !== undefined) {
    return cached;
  }
  if (!snapshot.has(LOCKFILE)) {
    return { names: EMPTY, extras: EMPTY };
  }
  const text = snapshot.readText(LOCKFILE);
  const offsets = lineOffsets(text);
  const starts = [...text.matchAll(/^\[\[package\]\]$/gm)].map(
    (match) => match.index,
  );
  const versions = new Map<
    string,
    { values: Set<string>; nameOffset: number }
  >();
  for (const [index, start] of starts.entries()) {
    const end = starts[index + 1] ?? text.length;
    const block = text.slice(start, end);
    const name = /^name = "([^"]+)"$/m.exec(block);
    const version = /^version = "([^"]+)"$/m.exec(block);
    if (name === null || version === null) {
      continue;
    }
    const key = name[1] ?? "";
    const entry = versions.get(key) ?? {
      values: new Set<string>(),
      nameOffset: start + name.index,
    };
    entry.values.add(version[1] ?? "");
    versions.set(key, entry);
  }
  const offenders: Offender[] = [];
  let names = 0;
  let extras = 0;
  for (const [name, entry] of versions) {
    if (entry.values.size <= 1) {
      continue;
    }
    names += 1;
    extras += entry.values.size - 1;
    offenders.push({
      path: LOCKFILE,
      line: lineNumberAt(offsets, entry.nameOffset),
      detail: `${name} (${[...entry.values].sort(compareUtf16).join(", ")})`,
    });
  }
  const result = {
    names: { actual: names, offenders },
    extras: { actual: extras, offenders },
  };
  DUPLICATE_CRATES.set(snapshot, result);
  return result;
}
