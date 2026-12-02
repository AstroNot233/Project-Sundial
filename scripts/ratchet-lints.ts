// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const KEY_PART = String.raw`"(?:[^"\\]|\\.)*"|'[^']*'|[A-Za-z0-9_-]+`;
const DOTTED_KEY = String.raw`(?:${KEY_PART})(?:\s*\.\s*(?:${KEY_PART}))*`;
const KEY_PARTS = new RegExp(KEY_PART, "g");
const HEADER = new RegExp(String.raw`^\[\[?\s*(${DOTTED_KEY})\s*\]\]?\s*(?:#.*)?$`);
const ASSIGNMENT = new RegExp(String.raw`^(${DOTTED_KEY})\s*=\s*(.*)$`);
const ALLOW = /^(?:["']allow["']|\{[^}]*\blevel\s*=\s*["']allow["'][^}]*\})\s*(?:#.*)?$/;
const INHERITS = /^true\s*(?:#.*)?$/;
const INLINE_INHERITS = /^\{\s*(?:"workspace"|'workspace'|workspace)\s*=\s*true\s*\}\s*(?:#.*)?$/;
const KEY_QUOTE = /^["']|["']$/g;
const INHERITANCE_KEY_PARTS = 2;

interface LintEvidence {
  readonly allows: Offender[];
  readonly doesNotInherit: Offender[];
}

const EVIDENCE = new WeakMap<RepositorySnapshot, LintEvidence>();

function keyParts(key: string): string[] {
  return [...key.matchAll(KEY_PARTS)].map(([part]) => part.replace(KEY_QUOTE, ""));
}

function isLintEntry(keys: readonly string[]): boolean {
  return keys[0] === "lints" || (keys[0] === "workspace" && keys[1] === "lints");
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
    if (isLintEntry(keys) && ALLOW.test(value)) {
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
