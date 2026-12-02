// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Counting primitives shared by the ratchet catalogue.
//
// These functions answer "how many" and "where"; the catalogue decides which
// of them are ceilings, floors or coverage placeholders.

import { findLines } from "./ratchet-rust.ts";
import {
  filesWithExtension,
  productionRustFiles,
  rustFilesUnder,
} from "./ratchet-snapshot.ts";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import { stripTypeScript } from "./ratchet-typescript.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const EMPTY: MetricValue = { actual: 0, offenders: [] };
const NEWLINE = "\n";
const EMPTY_STRING = "";
const COMMENT_PREFIX = "#";
const SKILLS_PREFIX = ".agents/skills/";
const LOCKFILES = new Set(["Cargo.lock", "pnpm-lock.yaml"]);
export const DESLOP_FILE = ".deslop-please.allow";
export const NODE_TEST_FILE = /^scripts\/[^/]+\.test\.ts$/;
const TS_ANY_FILE = /\.(?:ts|tsx)$/;
const TS_FILE = /\.(?:ts|tsx|js|jsx|mjs|cjs)$/;

export const TEST_ATTRIBUTE = "#\\[(?:tokio::|gpui::)?test\\b";
export const ALLOW_EXPECT = "#\\s*!?\\[[^\\]]*\\b(?:allow|expect)\\s*\\(";
export const EXPECT_ATTRIBUTE = "#\\s*!?\\[[^\\]]*\\bexpect\\s*\\(";
export const IGNORE_ATTRIBUTE = "#\\[ignore";
export const UNSAFE_TOKEN = "\\bunsafe\\b";
export const UNSAFE_ATTRIBUTE = "#\\[unsafe\\s*\\(";
export const UNSAFE_BLOCK = "\\bunsafe\\s*\\{";
export const UNSAFE_SIGNATURE = "\\bunsafe\\s+(?:fn|impl|trait|extern)\\b";
export const UNWRAP_CALL = "\\.unwrap\\s*\\(";
export const EXPECT_CALL = "\\.expect\\s*\\(";
export const PANIC_CALL = "\\bpanic!\\s*\\(";
export const TODO_CALL = "\\btodo!\\s*\\(";
export const UNIMPLEMENTED_CALL = "\\bunimplemented!\\s*\\(";
export const UNREACHABLE_CALL = "\\bunreachable!\\s*\\(";
export const NODE_TEST_CALL = "^[ \\t]*(?:void[ \\t]+)?(?:test|it)\\s*\\(";
export const ESLINT_DISABLE = "eslint" + "-disable(?:-next-line|-line)?";
export const TS_EXPECT_ERROR = "@" + "ts-" + "expect-error";
export const TS_IGNORE = "@" + "ts-" + "ignore";
export const TS_ANY =
  "(?:\\btype\\s+[A-Za-z_$][A-Za-z0-9_$]*\\s*=\\s*any\\b" +
  "|(?::|\\bas\\b|\\bsatisfies\\b|\\bextends\\b|[\\[<,|&>])\\s*any\\b)";
export const DEBT_MARKERS =
  "\\b(?:" +
  ["TO" + "DO", "FIX" + "ME", "HA" + "CK", "X" + "XX"].join("|") +
  ")\\b";

export const FILE_THRESHOLD_400 = 400;
export const FILE_THRESHOLD_450 = 450;
export const FILE_THRESHOLD_480 = 480;

export function scan(
  snapshot: RepositorySnapshot,
  files: readonly string[],
  source: string,
  stripped: boolean,
  flags = "g",
): MetricValue {
  const offenders: Offender[] = [];
  let actual = 0;
  for (const file of files) {
    const text = stripped ? snapshot.strippedRust(file) : snapshot.readText(file);
    const lines = findLines(text, source, flags);
    actual += lines.length;
    offenders.push(...lines.map((line) => ({ path: file, line })));
  }
  return { actual, offenders };
}

export function allRust(snapshot: RepositorySnapshot): readonly string[] {
  return filesWithExtension(snapshot, ".rs");
}

export function testRust(snapshot: RepositorySnapshot): readonly string[] {
  return allRust(snapshot).filter((file) => file.startsWith("tests/"));
}

export function scanMetric(
  selector: (snapshot: RepositorySnapshot) => readonly string[],
  source: string,
  stripped: boolean,
): (snapshot: RepositorySnapshot) => MetricValue {
  return (snapshot) => scan(snapshot, selector(snapshot), source, stripped);
}

export function productMetric(
  source: string,
): (snapshot: RepositorySnapshot) => MetricValue {
  return (snapshot) => scan(snapshot, productionRustFiles(snapshot), source, true);
}

export function panicFamily(snapshot: RepositorySnapshot): MetricValue {
  const parts = [
    productMetric(UNWRAP_CALL)(snapshot),
    productMetric(EXPECT_CALL)(snapshot),
    productMetric(PANIC_CALL)(snapshot),
    productMetric(TODO_CALL)(snapshot),
    productMetric(UNIMPLEMENTED_CALL)(snapshot),
  ];
  return {
    actual: parts.reduce((total, part) => total + part.actual, 0),
    offenders: parts.flatMap((part) => part.offenders),
  };
}

export function filesAtLeast(
  snapshot: RepositorySnapshot,
  threshold: number,
): MetricValue {
  const files = snapshot
    .codeFiles()
    .filter((file) => snapshot.lineCount(file) >= threshold);
  return { actual: files.length, offenders: files.map((path) => ({ path })) };
}

export function filesOver(
  snapshot: RepositorySnapshot,
  limit: number,
): MetricValue {
  const files = snapshot
    .codeFiles()
    .filter((file) => snapshot.lineCount(file) > limit);
  return { actual: files.length, offenders: files.map((path) => ({ path })) };
}

export function nonCommentLines(
  snapshot: RepositorySnapshot,
  file: string,
): MetricValue {
  if (!snapshot.has(file)) {
    return EMPTY;
  }
  const offenders: Offender[] = [];
  const lines = snapshot.readText(file).split(NEWLINE);
  for (const [index, line] of lines.entries()) {
    const trimmed = line.trim();
    if (trimmed !== EMPTY_STRING && !trimmed.startsWith(COMMENT_PREFIX)) {
      offenders.push({ path: file, line: index + 1 });
    }
  }
  return { actual: offenders.length, offenders };
}

export function todoMarkers(snapshot: RepositorySnapshot): MetricValue {
  const offenders: Offender[] = [];
  for (const file of snapshot.files) {
    if (
      file.startsWith(SKILLS_PREFIX) ||
      LOCKFILES.has(file) ||
      snapshot.isBinary(file)
    ) {
      continue;
    }
    const lines = findLines(snapshot.readText(file), DEBT_MARKERS);
    offenders.push(...lines.map((line) => ({ path: file, line })));
  }
  return { actual: offenders.length, offenders };
}

export function tsFiles(snapshot: RepositorySnapshot): readonly string[] {
  return snapshot.files.filter((file) => TS_FILE.test(file));
}

export function rustTestsUnder(
  snapshot: RepositorySnapshot,
  prefix: string,
): MetricValue {
  return scan(snapshot, rustFilesUnder(snapshot, prefix), TEST_ATTRIBUTE, true);
}

function scanTypeScript(
  snapshot: RepositorySnapshot,
  files: readonly string[],
  source: string,
  flags = "g",
): MetricValue {
  const offenders: Offender[] = [];
  let actual = 0;
  for (const file of files) {
    const text = stripTypeScript(snapshot.readText(file));
    const lines = findLines(text, source, flags);
    actual += lines.length;
    offenders.push(...lines.map((line) => ({ path: file, line })));
  }
  return { actual, offenders };
}

export function nodeTests(snapshot: RepositorySnapshot): MetricValue {
  return scanTypeScript(
    snapshot,
    snapshot.files.filter((name) => NODE_TEST_FILE.test(name)),
    NODE_TEST_CALL,
    "gm",
  );
}

export function tsAny(snapshot: RepositorySnapshot): MetricValue {
  return scanTypeScript(
    snapshot,
    snapshot.files.filter((name) => TS_ANY_FILE.test(name)),
    TS_ANY,
  );
}
