// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import { matchingDelimiter, topLevelEntries } from "./ratchet-toml.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const KEY_PART = String.raw`"(?:[^"\\]|\\.)*"|'[^']*'|[A-Za-z0-9_-]+`;
const DOTTED_KEY = String.raw`(?:${KEY_PART})(?:\s*\.\s*(?:${KEY_PART}))*`;
const KEY_PARTS = new RegExp(KEY_PART, "g");
const HEADER = new RegExp(String.raw`^\[\[?\s*(${DOTTED_KEY})\s*\]\]?\s*(?:#.*)?$`);
const ASSIGNMENT = new RegExp(String.raw`^(${DOTTED_KEY})\s*=\s*(.*)$`);
const ALLOW = /^(?:"allow"|'allow')\s*(?:#.*)?$/;
const INHERITS = /^true\s*(?:#.*)?$/;
const INLINE_INHERITS = /^\{\s*(?:"workspace"|'workspace'|workspace)\s*=\s*true\s*\}\s*(?:#.*)?$/;
const KEY_QUOTE = /^["']|["']$/g;
const INHERITANCE_KEY_PARTS = 2;
const PACKAGE_LINT_LEVEL = 4;
const WORKSPACE_LINT_LEVEL = 5;

interface LintEvidence {
  readonly allows: Offender[];
  readonly doesNotInherit: Offender[];
}

const EVIDENCE = new WeakMap<RepositorySnapshot, LintEvidence>();

function keyParts(key: string): string[] {
  return [...key.matchAll(KEY_PARTS)].map(([part]) => part.replace(KEY_QUOTE, ""));
}

function lintLevelDepth(keys: readonly string[]): number | undefined {
  if (keys[0] === "lints") {
    return PACKAGE_LINT_LEVEL;
  }
  if (keys[0] === "workspace" && (keys.length === 1 || keys[1] === "lints")) {
    return WORKSPACE_LINT_LEVEL;
  }
  return undefined;
}

function countLintAllows(keys: readonly string[], value: string): number {
  const levelDepth = lintLevelDepth(keys);
  if (levelDepth === undefined) {
    return 0;
  }
  const isLint = keys.length === levelDepth - 1;
  const isLevel = keys.length === levelDepth && keys[keys.length - 1] === "level";
  if ((isLint || isLevel) && ALLOW.test(value)) {
    return 1;
  }
  if (keys.length >= levelDepth || !value.startsWith("{")) {
    return 0;
  }
  const end = matchingDelimiter(value, 0, "{", "}");
  if (end < 0) {
    return 0;
  }
  return topLevelEntries(value.slice(1, end)).reduce((total, entry) => {
    const match = ASSIGNMENT.exec(entry);
    const key = match?.[1];
    const field = match?.[2];
    return key === undefined || field === undefined
      ? total
      : total + countLintAllows([...keys, ...keyParts(key)], field);
  }, 0);
}

function inheritsWorkspace(keys: readonly string[], value: string): boolean {
  if (keys[0] !== "lints") {
    return false;
  }
  return keys.length === 1
    ? INLINE_INHERITS.test(value)
    : keys[1] === "workspace" && keys.length === INHERITANCE_KEY_PARTS && INHERITS.test(value);
}

function collectManifestEvidence(path: string, text: string, evidence: LintEvidence): void {
  let section: readonly string[] = [];
  let packageLine: number | undefined;
  let inherits = false;
  for (const [index, line] of text.split("\n").entries()) {
    const trimmed = line.trim();
    const header = HEADER.exec(trimmed)?.[1];
    if (header !== undefined) {
      section = keyParts(header);
      if (section[0] === "package") {
        packageLine ??= index + 1;
      }
      continue;
    }
    const assignment = ASSIGNMENT.exec(trimmed);
    const key = assignment?.[1];
    const value = assignment?.[2];
    if (key === undefined || value === undefined) {
      continue;
    }
    const keys = [...section, ...keyParts(key)];
    if (keys[0] === "package") {
      packageLine ??= index + 1;
    }
    inherits ||= inheritsWorkspace(keys, value);
    const allowCount = countLintAllows(keys, value);
    for (let count = 0; count < allowCount; count += 1) {
      evidence.allows.push({ path, line: index + 1 });
    }
  }
  if (packageLine !== undefined && !inherits) {
    evidence.doesNotInherit.push({ path, line: packageLine });
  }
}

function lintEvidence(snapshot: RepositorySnapshot): LintEvidence {
  const cached = EVIDENCE.get(snapshot);
  if (cached !== undefined) {
    return cached;
  }
  const evidence: LintEvidence = { allows: [], doesNotInherit: [] };
  for (const file of snapshot.files) {
    if (file === "Cargo.toml" || file.endsWith("/Cargo.toml")) {
      collectManifestEvidence(file, snapshot.readText(file), evidence);
    }
  }
  EVIDENCE.set(snapshot, evidence);
  return evidence;
}

export function workspaceLintAllows(snapshot: RepositorySnapshot): MetricValue {
  const { allows } = lintEvidence(snapshot);
  return { actual: allows.length, offenders: allows };
}

export function cargoLintInheritanceExceptions(snapshot: RepositorySnapshot): MetricValue {
  const { doesNotInherit } = lintEvidence(snapshot);
  return { actual: doesNotInherit.length, offenders: doesNotInherit };
}
