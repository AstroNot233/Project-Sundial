// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Steps the packaging scripts share: where the tree is, which version it
// carries, and how a file lands in a package root.

import { chmodSync, copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

export const repoRoot = resolve(import.meta.dirname, "..", "..");

/// File modes the package payload uses.
export const EXECUTABLE = 0o755;
export const READABLE = 0o644;

/// The workspace manifest is the only place the version is written down.
export function workspaceVersion(): string {
  const manifest = readFileSync(join(repoRoot, "Cargo.toml"), "utf8");
  const version = /^version = "(.*)"$/m.exec(manifest)?.[1];
  if (version === undefined) {
    throw new Error("Cargo.toml declares no workspace version");
  }
  return version;
}

export function copyInto(source: string, target: string, mode: number): void {
  mkdirSync(dirname(target), { recursive: true });
  copyFileSync(source, target);
  chmodSync(target, mode);
}

/// `node script.ts <first> <second>`: neither argument has a default.
export function argument(value: string | undefined, name: string): string {
  if (value === undefined) {
    throw new Error(`missing argument: ${name}`);
  }
  return value;
}

export function requireTrue(condition: boolean, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

/// The package formats name the architecture differently: Debian says `amd64`,
/// RPM and AppImage say `x86_64`, and both say `aarch64`/`arm64` the same way.
export type Architecture = "x86_64" | "aarch64";

/// The ELF header carries the machine at a fixed offset, so the artifact names
/// follow the binary instead of a flag someone has to keep in step.
export function binaryArchitecture(binary: string): Architecture {
  const header = readFileSync(binary).subarray(0, ELF_IDENT_SIZE);
  const machine = header.readUInt16LE(ELF_MACHINE_OFFSET);
  if (machine === ELF_MACHINE_X86_64) {
    return "x86_64";
  }
  if (machine === ELF_MACHINE_AARCH64) {
    return "aarch64";
  }
  throw new Error(`unsupported ELF machine: ${machine.toString(HEX_RADIX)}`);
}

const ELF_IDENT_SIZE = 20;
const ELF_MACHINE_OFFSET = 18;
const ELF_MACHINE_X86_64 = 62;
const ELF_MACHINE_AARCH64 = 183;
const HEX_RADIX = 16;
