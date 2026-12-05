// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import test from "node:test";
import { pairLinks, verifyPair } from "./content-names-pair.ts";
import { lookupKey } from "./content-names-urls.ts";
import type { Link } from "./content-names-urls.ts";

void test("pairs variant labels without trailing game versions and accounts for unresolved variants", () => {
  const links: Link[] = [
    { provider: "modrinth", kind: "mod", key: "create", suffix: "forge/neoforge 1.18.2+" },
    { provider: "modrinth", kind: "mod", key: "create-fabric", suffix: "fabric/quilt" },
    { provider: "curseforge", kind: "mod", key: "create", suffix: "forge/neoforge" },
    { provider: "curseforge", kind: "mod", key: "create-fabric", suffix: "fabric/quilt" },
  ];
  const resolutions = new Map([
    ["modrinth:mod:create", "LNytGWDc"], ["modrinth:mod:create-fabric", "Xbc0uyRg"],
    ["curseforge:mod:create", "328085"], ["curseforge:mod:create-fabric", "624165"],
  ]);
  assert.deepEqual(pairLinks(links, resolutions), [
    { modern: "LNytGWDc", forge: "328085", confidence: "curated" },
    { modern: "Xbc0uyRg", forge: "624165", confidence: "curated" },
  ]);
  resolutions.delete("curseforge:mod:create");
  resolutions.delete("modrinth:mod:create-fabric");
  assert.deepEqual(pairLinks(links, resolutions), []);
});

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
