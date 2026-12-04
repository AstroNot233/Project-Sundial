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

function isRegularFile(path: string): boolean {
  return lstatSync(path, { throwIfNoEntry: false })?.isFile() ?? false;
}

const TREE_ENTRY = /^100(?:644|755) blob ([a-f0-9]+)\t([^]*)$/;

function snapshotSources(root: string, revision: string | undefined): ReadonlyMap<string, string> {
  const args = revision === undefined ? ["ls-files", "-z"] : ["ls-tree", "-rz", "--full-tree", revision];
  const output = execFileSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: MAX_GIT_OUTPUT });
  const sources = new Map<string, string>();
  for (const entry of output.split(NUL)) {
    const treeEntry = revision === undefined ? undefined : TREE_ENTRY.exec(entry);
    const path = revision === undefined ? entry : treeEntry?.[2];
    if (!path || (revision === undefined && !isRegularFile(join(root, path)))) {
      continue;
    }
    const file = normalizePath(path);
    if (sources.has(file) && (revision !== undefined || sources.get(file) !== path)) {
      throw new Error(`ratchet: tracked paths collide after normalisation at ${path}`);
    }
    sources.set(file, treeEntry?.[1] ?? path);
  }
  return sources;
}

/// Tracked files and their normalised text, read lazily.
export class RepositorySnapshot {
  readonly root: string;
  readonly files: readonly string[];
  private readonly fileSet: ReadonlySet<string>;
  private readonly sourcePaths: ReadonlyMap<string, string>;
  private readonly revision: string | undefined;
  private readonly textCache = new Map<string, string>();
  private readonly byteCache = new Map<string, Buffer>();
  private readonly strippedCache = new Map<string, string>();

  constructor(root: string, revision?: string) {
    this.root = root;
    this.revision = revision;
    this.sourcePaths = snapshotSources(root, revision);
    this.files = [...this.sourcePaths.keys()].sort(compareUtf16);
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
    const source = this.sourcePaths.get(file);
    const bytes = this.revision === undefined
      ? this.readWorkingFile(file, source ?? file)
      : this.readBlob(file, source);
    this.byteCache.set(file, bytes);
    return bytes;
  }

  private readWorkingFile(file: string, source: string): Buffer {
    const path = join(this.root, source);
    if (!isRegularFile(path)) {
      throw new Error(`ratchet: refusing to read non-regular file ${file}`);
    }
    return readFileSync(path);
  }

  private readBlob(file: string, object: string | undefined): Buffer {
    if (object === undefined) {
      throw new Error(`ratchet: missing tracked file ${file}`);
    }
    return execFileSync("git", ["cat-file", "blob", object], { cwd: this.root, maxBuffer: MAX_GIT_OUTPUT });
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
