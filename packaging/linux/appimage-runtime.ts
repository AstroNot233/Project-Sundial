// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Fetches the AppImage type-2 runtime with bounded retries and reuses a
// verified local copy when one is available.

import { createHash, randomUUID } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";

import type { Architecture } from "./package.ts";

/// Upstream publishes the runtime under a moving tag, so the bytes are pinned,
/// per architecture.
const RUNTIMES: Record<Architecture, RuntimeSpec> = {
  x86_64: {
    url: "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64",
    sha256: "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46",
  },
  aarch64: {
    url: "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-aarch64",
    sha256: "9a72a744d221576c9347ec074243acc5c3c7568896b12714e0e82e9f0bf47900",
  },
};

const USER_AGENT =
  "axlauncher-appimage-packaging (+https://github.com/Axolotl-Launcher/Project-Sundial)";
const DEFAULT_ATTEMPTS = 4;
const INITIAL_BACKOFF_MS = 1_000;
const MAX_BACKOFF_MS = 8_000;
const ATTEMPT_TIMEOUT_MS = 60_000;
const BACKOFF_FACTOR = 2;
const SERVER_ERROR_MIN = 500;
const SERVER_ERROR_MAX = 599;
const REQUEST_TIMEOUT_STATUS = 408;
const TOO_MANY_REQUESTS_STATUS = 429;
const CDN_UNKNOWN_ERROR_STATUS = 618;
const TRANSIENT_STATUSES = new Set([
  REQUEST_TIMEOUT_STATUS,
  TOO_MANY_REQUESTS_STATUS,
  CDN_UNKNOWN_ERROR_STATUS,
]);

export interface RuntimeSpec {
  readonly url: string;
  readonly sha256: string;
}

export interface RuntimeRequest {
  readonly architecture: Architecture;
  readonly spec: RuntimeSpec;
}

export interface FetchResponse {
  readonly ok: boolean;
  readonly status: number;
  arrayBuffer(): Promise<ArrayBuffer>;
}

export interface FetchInit {
  readonly headers: Record<string, string>;
  readonly signal: AbortSignal;
}

export type FetchRuntime = (
  url: string,
  init: FetchInit,
) => Promise<FetchResponse>;

export interface RuntimeOptions {
  readonly fetch?: FetchRuntime;
  readonly sleep?: (milliseconds: number) => Promise<void>;
  readonly attempts?: number;
  readonly initialBackoffMs?: number;
  readonly maxBackoffMs?: number;
  readonly attemptTimeoutMs?: number;
  readonly cacheDir?: string;
}

export class RuntimeDownloadError extends Error {
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "RuntimeDownloadError";
  }
}

class AttemptTimeoutError extends Error {
  constructor(milliseconds: number) {
    super(`attempt timed out after ${String(milliseconds)} ms`);
    this.name = "AttemptTimeoutError";
  }
}

export function parseArchitecture(name: string): Architecture {
  if (name === "x86_64" || name === "aarch64") {
    return name;
  }
  throw new Error(`unsupported architecture: ${name}`);
}

export function runtimeRequest(architecture: Architecture): RuntimeRequest {
  return { architecture, spec: RUNTIMES[architecture] };
}

/// GitHub Actions keys the runtime cache by both values, so moving the pin
/// starts a new cache entry instead of reusing different bytes.
export function runtimeCacheKey(architecture: Architecture): string {
  return `appimage-runtime-${architecture}-${RUNTIMES[architecture].sha256}`;
}

export function runtimeCachePath(
  cacheDir: string,
  request: RuntimeRequest,
): string {
  return join(
    cacheDir,
    `runtime-${request.architecture}-${request.spec.sha256}`,
  );
}

/// Returns the runtime bytes only after the recorded SHA-256 matches. A valid
/// cache entry avoids the network; a corrupt one is replaced by a verified
/// download.
export async function resolveRuntime(
  request: RuntimeRequest,
  options: RuntimeOptions = {},
): Promise<Buffer> {
  const cachePath =
    options.cacheDir === undefined
      ? undefined
      : runtimeCachePath(options.cacheDir, request);
  if (cachePath !== undefined) {
    const cached = readVerifiedCache(cachePath, request.spec.sha256);
    if (cached !== undefined) {
      return cached;
    }
  }

  const bytes = await downloadRuntime(request.spec, options);
  if (cachePath !== undefined) {
    updateCache(cachePath, bytes);
  }
  return bytes;
}

async function downloadRuntime(
  spec: RuntimeSpec,
  options: RuntimeOptions,
): Promise<Buffer> {
  const attempts = options.attempts ?? DEFAULT_ATTEMPTS;
  const initialBackoffMs = options.initialBackoffMs ?? INITIAL_BACKOFF_MS;
  const maxBackoffMs = options.maxBackoffMs ?? MAX_BACKOFF_MS;
  const attemptTimeoutMs = options.attemptTimeoutMs ?? ATTEMPT_TIMEOUT_MS;
  const fetchRuntime = options.fetch ?? globalFetch;
  const sleep = options.sleep ?? defaultSleep;
  if (!Number.isInteger(attempts) || attempts < 1) {
    throw new RangeError(
      `runtime download attempts must be a positive integer, received ${String(attempts)}`,
    );
  }
  if (!Number.isInteger(attemptTimeoutMs) || attemptTimeoutMs < 1) {
    throw new RangeError(
      `runtime download attempt timeout must be a positive integer, received ${String(attemptTimeoutMs)}`,
    );
  }

  let lastError: RuntimeDownloadError | undefined;
  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    const outcome = await attemptDownload(spec, fetchRuntime, attemptTimeoutMs);
    if (outcome.kind === "success") {
      return outcome.bytes;
    }
    if (!outcome.retryable) {
      throw outcome.error;
    }
    lastError = outcome.error;
    if (attempt < attempts) {
      await sleep(backoffDelay(attempt, initialBackoffMs, maxBackoffMs));
    }
  }

  if (lastError === undefined) {
    throw new RuntimeDownloadError("runtime download made no attempt");
  }
  throw new RuntimeDownloadError(
    `runtime download failed after ${String(attempts)} attempts: ${lastError.message}`,
    { cause: lastError },
  );
}

type AttemptOutcome =
  | { readonly kind: "success"; readonly bytes: Buffer }
  | {
      readonly kind: "failure";
      readonly error: RuntimeDownloadError;
      readonly retryable: boolean;
    };

async function attemptDownload(
  spec: RuntimeSpec,
  fetchRuntime: FetchRuntime,
  attemptTimeoutMs: number,
): Promise<AttemptOutcome> {
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const deadline = new Promise<never>((_resolve, reject) => {
    timer = setTimeout(() => {
      controller.abort();
      reject(new AttemptTimeoutError(attemptTimeoutMs));
    }, attemptTimeoutMs);
  });

  try {
    let response: FetchResponse;
    try {
      response = await Promise.race([
        fetchRuntime(spec.url, {
          headers: { "User-Agent": USER_AGENT },
          signal: controller.signal,
        }),
        deadline,
      ]);
    } catch (error) {
      return retryableFailure(error, "network error");
    }

    if (!response.ok) {
      return {
        kind: "failure",
        error: new RuntimeDownloadError(
          `runtime download failed: HTTP ${String(response.status)} from ${spec.url}`,
        ),
        retryable: isTransientStatus(response.status),
      };
    }

    let bytes: Buffer;
    try {
      bytes = Buffer.from(await Promise.race([response.arrayBuffer(), deadline]));
    } catch (error) {
      return retryableFailure(error, "response body");
    }

    const digest = sha256(bytes);
    if (digest !== spec.sha256) {
      return {
        kind: "failure",
        error: new RuntimeDownloadError(
          `runtime download failed: SHA-256 mismatch for ${spec.url} (expected ${spec.sha256}, received ${digest})`,
        ),
        retryable: false,
      };
    }
    return { kind: "success", bytes };
  } finally {
    if (timer !== undefined) {
      clearTimeout(timer);
    }
  }
}

function retryableFailure(error: unknown, context: string): AttemptOutcome {
  const failure =
    error instanceof AttemptTimeoutError
      ? new RuntimeDownloadError(`runtime download failed: ${error.message}`, {
          cause: error,
        })
      : new RuntimeDownloadError(
          `runtime download failed: ${context}: ${messageOf(error)}`,
          { cause: error },
        );
  return { kind: "failure", error: failure, retryable: true };
}

function isTransientStatus(status: number): boolean {
  return (
    TRANSIENT_STATUSES.has(status) ||
    (status >= SERVER_ERROR_MIN && status <= SERVER_ERROR_MAX)
  );
}

function backoffDelay(
  attempt: number,
  initialBackoffMs: number,
  maxBackoffMs: number,
): number {
  return Math.min(
    initialBackoffMs * BACKOFF_FACTOR ** (attempt - 1),
    maxBackoffMs,
  );
}

function readVerifiedCache(
  path: string,
  expectedSha256: string,
): Buffer | undefined {
  let bytes: Buffer;
  try {
    bytes = readFileSync(path);
  } catch {
    return undefined;
  }
  return sha256(bytes) === expectedSha256 ? bytes : undefined;
}

function updateCache(path: string, bytes: Buffer): void {
  const temporary = `${path}.${process.pid.toString()}.${randomUUID()}.tmp`;
  try {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(temporary, bytes);
    renameSync(temporary, path);
  } catch (error) {
    console.warn(
      `warning: could not update the AppImage runtime cache ${path}: ${messageOf(error)}`,
    );
  } finally {
    removeTemporary(temporary);
  }
}

function removeTemporary(path: string): void {
  if (!existsSync(path)) {
    return;
  }
  try {
    rmSync(path, { force: true });
  } catch (error) {
    console.warn(
      `warning: could not remove the temporary AppImage runtime ${path}: ${messageOf(error)}`,
    );
  }
}

function sha256(bytes: Buffer): string {
  return createHash("sha256").update(bytes).digest("hex");
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function defaultSleep(milliseconds: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, milliseconds);
  });
}

function globalFetch(url: string, init: FetchInit): Promise<FetchResponse> {
  return fetch(url, init);
}
