// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Duplicate crate versions in Cargo.lock.
//
// The scan caches once per snapshot and indexes newline offsets so repeated
// catalogue lookups do not rescan the lockfile.

import { compareUtf16 } from "./ratchet-snapshot.ts";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const EMPTY: MetricValue = { actual: 0, offenders: [] };
const LOCKFILE = "Cargo.lock";
const NEWLINE = "\n";
const MIDPOINT_DIVISOR = 2;
const DUPLICATE_CRATES = new WeakMap<RepositorySnapshot, DuplicateCrates>();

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
    Map<string, number>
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
    const entry = versions.get(key) ?? new Map<string, number>();
    if (!entry.has(version[1] ?? "")) {
      entry.set(version[1] ?? "", start + name.index);
    }
    versions.set(key, entry);
  }
  const offenders: Offender[] = [];
  let names = 0;
  let extras = 0;
  for (const [name, entry] of versions) {
    if (entry.size <= 1) {
      continue;
    }
    names += 1;
    extras += entry.size - 1;
    const detail = `${name} (${[...entry.keys()].sort(compareUtf16).join(", ")})`;
    offenders.push(...[...entry.values()].map((offset) => ({
      path: LOCKFILE, line: lineNumberAt(offsets, offset), detail, subject: name,
    })));
  }
  const result = {
    names: { actual: names, offenders },
    extras: { actual: extras, offenders },
  };
  DUPLICATE_CRATES.set(snapshot, result);
  return result;
}
