// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// A deterministic view of the tracked tree.
//
// Files come from `git ls-files -z`, paths are normalised to `/` for matching,
// and text is normalised to LF. Disk access keeps Git's literal spelling so a
// POSIX filename containing a backslash is not turned into a directory.

import { execFileSync } from "node:child_process";
import { lstatSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { countLines, isCodeFile } from "./check-file-length.ts";
import { stripRust } from "./ratchet-rust.ts";

/// Enough room for `git ls-files -z` in a large checkout.
const MAX_GIT_OUTPUT = 67_108_864;
const NOT_FOUND = -1;
const NUL = "\0";
const NEWLINE = "\n";
const CARRIAGE_RETURN = "\r";
const BACKSLASH = "\\";
const FORWARD_SLASH = "/";
const BYTE_ZERO = 0;

const EXCLUDED_SEGMENTS = [
  "node_modules",
  "target",
  "dist",
  ".turbo",
  ".git",
] as const;

export function normalizePath(file: string): string {
  return file.replaceAll(BACKSLASH, FORWARD_SLASH);
}

export function normalizeText(text: string): string {
  return text.replaceAll(CARRIAGE_RETURN + NEWLINE, NEWLINE);
}

/// Compare by UTF-16 code unit, never by locale.
export function compareUtf16(left: string, right: string): number {
  if (left < right) {
    return NOT_FOUND;
  }
  if (left > right) {
    return 1;
  }
  return 0;
}

function isExcluded(file: string): boolean {
  const segments = file.split(FORWARD_SLASH);
  return EXCLUDED_SEGMENTS.some((excluded) => segments.includes(excluded));
}

function isRegularFile(path: string): boolean {
  return lstatSync(path, { throwIfNoEntry: false })?.isFile() ?? false;
}

interface TrackedFiles {
  readonly files: readonly string[];
  readonly sources: ReadonlyMap<string, string>;
}

function trackedFiles(root: string): TrackedFiles {
  const output = execFileSync("git", ["ls-files", "-z"], {
    cwd: root,
    maxBuffer: MAX_GIT_OUTPUT,
  });
  const entries = output
    .toString("utf8")
    .split(NUL)
    .filter((file) => file.length > 0);
  const files: string[] = [];
  const sources = new Map<string, string>();
  for (const source of entries) {
    const file = normalizePath(source);
    if (isExcluded(file) || !isRegularFile(join(root, source))) {
      continue;
    }
    const existing = sources.get(file);
    if (existing !== undefined) {
      if (existing === source) {
        continue;
      }
      throw new Error(
        `ratchet: tracked paths collide after normalisation: ${existing} and ${source}`,
      );
    }
    files.push(file);
    sources.set(file, source);
  }
  return { files: files.sort(compareUtf16), sources };
}

/// Tracked files and their normalised text, read lazily.
export class RepositorySnapshot {
  readonly root: string;
  readonly files: readonly string[];
  private readonly fileSet: ReadonlySet<string>;
  private readonly sourcePaths: ReadonlyMap<string, string>;
  private readonly textCache = new Map<string, string>();
  private readonly byteCache = new Map<string, Buffer>();
  private readonly strippedCache = new Map<string, string>();

  constructor(root: string) {
    this.root = root;
    const tracked = trackedFiles(root);
    this.files = tracked.files;
    this.sourcePaths = tracked.sources;
    this.fileSet = new Set(this.files);
  }

  has(file: string): boolean {
    return this.fileSet.has(file);
  }

  readBytes(file: string): Buffer {
    const cached = this.byteCache.get(file);
    if (cached !== undefined) {
      return cached;
    }
    const path = join(this.root, this.sourcePaths.get(file) ?? file);
    if (!isRegularFile(path)) {
      throw new Error(`ratchet: refusing to read non-regular file ${file}`);
    }
    const bytes = readFileSync(path);
    this.byteCache.set(file, bytes);
    return bytes;
  }

  /// UTF-8 text with CRLF normalised to LF.
  readText(file: string): string {
    const cached = this.textCache.get(file);
    if (cached !== undefined) {
      return cached;
    }
    const text = normalizeText(this.readBytes(file).toString("utf8"));
    this.textCache.set(file, text);
    return text;
  }

  /// True when the file contains a NUL byte, the cheap binary heuristic.
  isBinary(file: string): boolean {
    return this.readBytes(file).includes(BYTE_ZERO);
  }

  codeFiles(): readonly string[] {
    return this.files.filter(isCodeFile);
  }

  lineCount(file: string): number {
    return countLines(this.readText(file));
  }

  /// Rust source with comments and strings blanked, cached per file.
  strippedRust(file: string): string {
    const cached = this.strippedCache.get(file);
    if (cached !== undefined) {
      return cached;
    }
    const stripped = stripRust(this.readText(file));
    this.strippedCache.set(file, stripped);
    return stripped;
  }
}

/// The tracked files that end in `extension`.
export function filesWithExtension(
  snapshot: RepositorySnapshot,
  extension: string,
): readonly string[] {
  return snapshot.files.filter((file) => file.endsWith(extension));
}

/// Production Rust files: tracked `.rs` files outside `tests/`.
export function productionRustFiles(
  snapshot: RepositorySnapshot,
): readonly string[] {
  return filesWithExtension(snapshot, ".rs").filter(
    (file) => !file.startsWith("tests/"),
  );
}

/// The files under `prefix` that carry Rust test attributes.
export function rustFilesUnder(
  snapshot: RepositorySnapshot,
  prefix: string,
): readonly string[] {
  return filesWithExtension(snapshot, ".rs").filter((file) =>
    file.startsWith(prefix),
  );
}
