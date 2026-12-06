// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { resolveLinks } from "./content-names-resolve.ts";
import type { Link } from "./content-names-urls.ts";

void test("batches Modrinth, scopes CurseForge by class, and reuses cached answers", async () => {
  const cache = join(mkdtempSync(join(tmpdir(), "content-names-")), "cache.jsonl");
  const links: Link[] = [
    { provider: "modrinth", kind: "mod", key: "create", suffix: "" },
    { provider: "curseforge", kind: "mod", key: "create", suffix: "" },
    { provider: "curseforge", kind: "mod", key: "100", suffix: "" },
  ];
  const requestCount = 2;
  let requests = 0;
  const read: typeof fetch = (input) => {
    requests++;
    const url = input as URL;
    if (url.hostname === "api.modrinth.com") {
      assert.deepEqual(JSON.parse(url.searchParams.get("ids") ?? "null"), ["create"]);
      return Promise.resolve(Response.json([{ id: "abcd1234", slug: "create" }]));
    }
    assert.equal(url.searchParams.get("classId"), "6");
    return Promise.resolve(Response.json({ data: [{ id: 100, slug: "create", classId: 6 }, { id: 101, slug: "create", classId: 12 }] }));
  };
  const first = await resolveLinks(links, cache, "mock-key", read);
  assert.equal(requests, requestCount);
  assert.deepEqual(first, await resolveLinks(links, cache, "", read));
  assert.equal(requests, requestCount);
});
