// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Covers the AppImage runtime download policy: transient failures retry,
// permanent failures do not, the hash is mandatory, and a verified local copy
// avoids the network.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { test } from "node:test";

import {
  type FetchResponse,
  type FetchRuntime,
  RuntimeDownloadError,
  parseArchitecture,
  resolveRuntime,
  runtimeCacheKey,
  runtimeCachePath,
  type RuntimeRequest,
} from "../packaging/linux/appimage-runtime.ts";

const ARCHITECTURE = parseArchitecture("x86_64");
const PAYLOAD = Buffer.from("AppImage type-2 runtime\n");
const REQUEST: RuntimeRequest = {
  architecture: ARCHITECTURE,
  spec: {
    url: "https://example.test/runtime-x86_64",
    sha256: sha256(PAYLOAD),
  },
};

const HTTP_OK = 200;
const HTTP_BAD_REQUEST = 400;
const HTTP_FORBIDDEN = 403;
const HTTP_NOT_FOUND = 404;
const HTTP_REQUEST_TIMEOUT = 408;
const HTTP_TOO_MANY_REQUESTS = 429;
const HTTP_INTERNAL_ERROR = 500;
const HTTP_BAD_GATEWAY = 502;
const HTTP_SERVICE_UNAVAILABLE = 503;
const CDN_UNKNOWN_ERROR = 618;
const RETRYABLE_STATUSES = [
  HTTP_REQUEST_TIMEOUT,
  HTTP_TOO_MANY_REQUESTS,
  HTTP_INTERNAL_ERROR,
  HTTP_BAD_GATEWAY,
  HTTP_SERVICE_UNAVAILABLE,
  CDN_UNKNOWN_ERROR,
] as const;
const PERMANENT_STATUSES = [
  HTTP_BAD_REQUEST,
  HTTP_FORBIDDEN,
  HTTP_NOT_FOUND,
] as const;

const TEST_ATTEMPTS = 3;
const TEST_ATTEMPT_TIMEOUT_MS = 20;
const FIRST_DELAY_MS = 10;
const SECOND_DELAY_MS = 20;
const TWO_CALLS = 2;

interface FetchHarness {
  readonly fetch: FetchRuntime;
  readonly calls: FetchCall[];
}

interface FetchCall {
  readonly url: string;
  readonly headers: Record<string, string>;
  readonly signal: AbortSignal;
}

interface SleepHarness {
  readonly sleep: (milliseconds: number) => Promise<void>;
  readonly delays: number[];
}

function sha256(bytes: Buffer): string {
  return createHash("sha256").update(bytes).digest("hex");
}

function fetchResponse(status: number, bytes: Buffer = PAYLOAD): FetchResponse {
  return {
    ok: status === HTTP_OK,
    status,
    arrayBuffer: () => Promise.resolve(new Uint8Array(bytes).buffer),
  };
}

function stalledBodyResponse(): FetchResponse {
  return {
    ok: true,
    status: HTTP_OK,
    arrayBuffer: () => new Promise<ArrayBuffer>(() => {}),
  };
}

function sequenceFetch(
  outcomes: readonly (FetchResponse | Error | "stall")[],
): FetchHarness {
  const calls: FetchCall[] = [];
  let next = 0;
  const fetchRuntime: FetchRuntime = (url, init) => {
    calls.push({ url, headers: init.headers, signal: init.signal });
    const outcome = outcomes[next];
    next += 1;
    if (outcome === undefined) {
      throw new Error("unexpected runtime fetch");
    }
    if (outcome === "stall") {
      return new Promise<FetchResponse>(() => {});
    }
    if (outcome instanceof Error) {
      throw outcome;
    }
    return Promise.resolve(outcome);
  };
  return { fetch: fetchRuntime, calls };
}

function recordSleep(): SleepHarness {
  const delays: number[] = [];
  return {
    delays,
    sleep: (milliseconds: number): Promise<void> => {
      delays.push(milliseconds);
      return Promise.resolve();
    },
  };
}

function retryOptions(harness: FetchHarness, sleep: SleepHarness): {
  readonly fetch: FetchRuntime;
  readonly sleep: (milliseconds: number) => Promise<void>;
  readonly attempts: number;
  readonly initialBackoffMs: number;
  readonly maxBackoffMs: number;
  readonly attemptTimeoutMs: number;
} {
  return {
    fetch: harness.fetch,
    sleep: sleep.sleep,
    attempts: TEST_ATTEMPTS,
    initialBackoffMs: FIRST_DELAY_MS,
    maxBackoffMs: SECOND_DELAY_MS,
    attemptTimeoutMs: TEST_ATTEMPT_TIMEOUT_MS,
  };
}

function runtimeError(error: unknown): RuntimeDownloadError {
  assert.ok(
    error instanceof RuntimeDownloadError,
    `expected RuntimeDownloadError, received ${String(error)}`,
  );
  return error;
}

for (const status of RETRYABLE_STATUSES) {
  void test(`retries HTTP ${String(status)} and then succeeds`, async () => {
    const fetches = sequenceFetch([
      fetchResponse(status),
      fetchResponse(HTTP_OK),
    ]);
    const sleeps = recordSleep();

    const bytes = await resolveRuntime(
      REQUEST,
      retryOptions(fetches, sleeps),
    );

    assert.deepEqual(bytes, PAYLOAD);
    assert.equal(fetches.calls.length, TWO_CALLS);
    assert.deepEqual(sleeps.delays, [FIRST_DELAY_MS]);
  });
}

void test("retries a network error and then succeeds", async () => {
  const fetches = sequenceFetch([
    new Error("socket closed"),
    fetchResponse(HTTP_OK),
  ]);
  const sleeps = recordSleep();

  const bytes = await resolveRuntime(REQUEST, retryOptions(fetches, sleeps));

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, TWO_CALLS);
  assert.deepEqual(sleeps.delays, [FIRST_DELAY_MS]);
});

void test("retries a failed response body read and then succeeds", async () => {
  const brokenResponse: FetchResponse = {
    ok: true,
    status: HTTP_OK,
    arrayBuffer: () => Promise.reject(new Error("connection reset")),
  };
  const fetches = sequenceFetch([
    brokenResponse,
    fetchResponse(HTTP_OK),
  ]);
  const sleeps = recordSleep();

  const bytes = await resolveRuntime(REQUEST, retryOptions(fetches, sleeps));

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, TWO_CALLS);
  assert.deepEqual(sleeps.delays, [FIRST_DELAY_MS]);
});

void test("retries a stalled request after aborting it", async () => {
  const fetches = sequenceFetch(["stall", fetchResponse(HTTP_OK)]);
  const sleeps = recordSleep();

  const bytes = await resolveRuntime(REQUEST, retryOptions(fetches, sleeps));

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, TWO_CALLS);
  assert.equal(fetches.calls[0]?.signal.aborted, true);
});

void test("retries a stalled response body after aborting it", async () => {
  const fetches = sequenceFetch([
    stalledBodyResponse(),
    fetchResponse(HTTP_OK),
  ]);
  const sleeps = recordSleep();

  const bytes = await resolveRuntime(REQUEST, retryOptions(fetches, sleeps));

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, TWO_CALLS);
  assert.equal(fetches.calls[0]?.signal.aborted, true);
});

void test("retry exhaustion reports the URL, status, attempts and delays", async () => {
  const fetches = sequenceFetch([
    fetchResponse(CDN_UNKNOWN_ERROR),
    fetchResponse(CDN_UNKNOWN_ERROR),
    fetchResponse(CDN_UNKNOWN_ERROR),
  ]);
  const sleeps = recordSleep();

  await assert.rejects(
    resolveRuntime(REQUEST, retryOptions(fetches, sleeps)),
    (error: unknown) => {
      const failure = runtimeError(error);
      assert.match(failure.message, /runtime download failed after 3 attempts/);
      assert.match(failure.message, /HTTP 618/);
      assert.match(failure.message, /https:\/\/example\.test\/runtime-x86_64/);
      return true;
    },
  );
  assert.equal(fetches.calls.length, TEST_ATTEMPTS);
  assert.deepEqual(sleeps.delays, [FIRST_DELAY_MS, SECOND_DELAY_MS]);
});

for (const status of PERMANENT_STATUSES) {
  void test(`does not retry permanent HTTP ${String(status)}`, async () => {
    const fetches = sequenceFetch([fetchResponse(status)]);
    const sleeps = recordSleep();

    await assert.rejects(
      resolveRuntime(REQUEST, retryOptions(fetches, sleeps)),
      (error: unknown) => {
        const failure = runtimeError(error);
        assert.match(
          failure.message,
          new RegExp(`HTTP ${String(status)} from`),
        );
        return true;
      },
    );
    assert.equal(fetches.calls.length, 1);
    assert.deepEqual(sleeps.delays, []);
  });
}

void test("rejects a downloaded payload whose SHA-256 does not match", async (context) => {
  const directory = mkdtempSync(join(tmpdir(), "appimage-runtime-"));
  context.after(() => {
    rmSync(directory, { recursive: true, force: true });
  });
  const fetches = sequenceFetch([
    fetchResponse(HTTP_OK, Buffer.from("tampered runtime")),
  ]);
  const sleeps = recordSleep();

  await assert.rejects(
    resolveRuntime(REQUEST, {
      ...retryOptions(fetches, sleeps),
      cacheDir: directory,
    }),
    (error: unknown) => {
      assert.match(runtimeError(error).message, /SHA-256 mismatch/);
      return true;
    },
  );
  assert.equal(fetches.calls.length, 1);
  assert.deepEqual(sleeps.delays, []);
  assert.equal(existsSync(runtimeCachePath(directory, REQUEST)), false);
});

void test("a valid local cache skips the network", async (context) => {
  const directory = mkdtempSync(join(tmpdir(), "appimage-runtime-"));
  context.after(() => {
    rmSync(directory, { recursive: true, force: true });
  });
  writeFileSync(runtimeCachePath(directory, REQUEST), PAYLOAD);
  const fetches = sequenceFetch([]);

  const bytes = await resolveRuntime(REQUEST, {
    fetch: fetches.fetch,
    cacheDir: directory,
  });

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, 0);
});

void test("a corrupt cache is replaced by a verified download", async (context) => {
  const directory = mkdtempSync(join(tmpdir(), "appimage-runtime-"));
  context.after(() => {
    rmSync(directory, { recursive: true, force: true });
  });
  const cachePath = runtimeCachePath(directory, REQUEST);
  writeFileSync(cachePath, Buffer.from("corrupt runtime"));
  const fetches = sequenceFetch([fetchResponse(HTTP_OK)]);

  const bytes = await resolveRuntime(REQUEST, {
    fetch: fetches.fetch,
    cacheDir: directory,
  });

  assert.deepEqual(bytes, PAYLOAD);
  assert.equal(fetches.calls.length, 1);
  assert.deepEqual(readFileSync(cachePath), PAYLOAD);

  const secondFetch = sequenceFetch([]);
  const cached = await resolveRuntime(REQUEST, {
    fetch: secondFetch.fetch,
    cacheDir: directory,
  });
  assert.deepEqual(cached, PAYLOAD);
  assert.equal(secondFetch.calls.length, 0);
});

void test("a corrupt cache is not accepted when the download also fails", async (context) => {
  const directory = mkdtempSync(join(tmpdir(), "appimage-runtime-"));
  context.after(() => {
    rmSync(directory, { recursive: true, force: true });
  });
  const cachePath = runtimeCachePath(directory, REQUEST);
  const corrupt = Buffer.from("corrupt runtime");
  writeFileSync(cachePath, corrupt);
  const fetches = sequenceFetch([
    fetchResponse(HTTP_INTERNAL_ERROR),
    fetchResponse(HTTP_INTERNAL_ERROR),
    fetchResponse(HTTP_INTERNAL_ERROR),
  ]);
  const sleeps = recordSleep();

  await assert.rejects(
    resolveRuntime(REQUEST, {
      ...retryOptions(fetches, sleeps),
      cacheDir: directory,
    }),
    (error: unknown) => {
      assert.match(runtimeError(error).message, /after 3 attempts/);
      return true;
    },
  );
  assert.deepEqual(readFileSync(cachePath), corrupt);
});

void test("runtime requests carry an identifying User-Agent", async () => {
  const fetches = sequenceFetch([fetchResponse(HTTP_OK)]);

  await resolveRuntime(REQUEST, { fetch: fetches.fetch });

  const userAgent = fetches.calls[0]?.headers["User-Agent"];
  assert.ok(userAgent !== undefined);
  assert.match(userAgent, /^axlauncher-appimage-packaging/);
});

void test("the cache key carries the architecture and runtime SHA-256", () => {
  const key = runtimeCacheKey(ARCHITECTURE);
  assert.match(key, /^appimage-runtime-x86_64-[0-9a-f]{64}$/);
});

void test("package.json runs this file through pnpm test:scripts", () => {
  const root = join(import.meta.dirname, "..");
  const manifest = JSON.parse(
    readFileSync(join(root, "package.json"), "utf8"),
  ) as { readonly scripts?: Readonly<Record<string, string>> };
  const arguments_ = manifest.scripts?.["test:scripts"]?.split(" ");
  assert.ok(arguments_?.includes("--test") && arguments_.includes("scripts/*.test.ts"));

  const testPath = relative(root, import.meta.filename).replaceAll("\\", "/");
  assert.match(testPath, /^scripts\/[^/]+\.test\.ts$/);
});
