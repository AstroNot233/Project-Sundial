// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import test from "node:test";
import { pairLinks, verifyPair } from "./content-names-pair.ts";
import { lookupKey } from "./content-names-urls.ts";
import type { Link } from "./content-names-urls.ts";

void test("pairs only unambiguous suffixes within the same kind", () => {
  const links: Link[] = [
    { provider: "modrinth", kind: "mod", key: "modern", suffix: "fabric" },
    { provider: "modrinth", kind: "mod", key: "variant", suffix: "forge" },
    { provider: "curseforge", kind: "mod", key: "forge", suffix: "fabric" },
    { provider: "curseforge", kind: "shader", key: "shader", suffix: "forge" },
  ];
  const resolutions = new Map(links.map((link) => [lookupKey(link), link.key]));
  assert.deepEqual(pairLinks(links, resolutions), [{ modern: "modern", forge: "forge", confidence: "curated" }]);
});

void test("verification requires a matching SHA-1", () => {
  const pair = { modern: "modern", forge: "10", confidence: "curated" } as const;
  const hash = "abababababababababababababababababababab";
  assert.equal(verifyPair(pair, new Set([hash]), [hash.toUpperCase()]).confidence, "verified");
  assert.equal(verifyPair(pair, new Set([hash]), ["not-a-hash"]).confidence, "curated");
});
