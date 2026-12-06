// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import test from "node:test";
import { readLink } from "./content-names-urls.ts";

void test("normalizes project URLs and provider tooltip suffixes", () => {
  assert.deepEqual(readLink("https://modrinth.com/mod/jei/version/1", "Modrinth： Forge"), { provider: "modrinth", kind: "mod", key: "jei", suffix: "forge" });
  assert.deepEqual(readLink("https://www.curseforge.com/minecraft/texture-packs/example/download/42", "CurseForge: Forge"), { provider: "curseforge", kind: "resourcepack", key: "example", suffix: "forge" });
  assert.deepEqual(readLink("https://files.xmdhs.com/curseforge/info?id=238222", null), { provider: "curseforge", kind: "mod", key: "238222", suffix: "" });
  assert.equal(readLink("https://media.forgecdn.net/files/23/example.jar", null), undefined);
  assert.equal(readLink("https://modrinth.com.evil.example/mod/jei", null), undefined);
});
