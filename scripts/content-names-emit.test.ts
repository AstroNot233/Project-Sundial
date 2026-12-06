// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { chineseTag, writeNames } from "./content-names-emit.ts";
import type { Entry } from "./content-names-emit.ts";

void test("emits only names, allowed tags, references, and pairs", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "content-names-"));
  context.after(() => { rmSync(directory, { recursive: true, force: true }); });
  const path = join(directory, "names.sqlite3");
  const item: Entry = { zh: " 机械动力\n", en: "Create", abbreviations: "C", tags: ["优化", "优化", "MCreator"], links: [
    { provider: "modrinth", kind: "mod", key: "create", suffix: "" },
    { provider: "curseforge", kind: "mod", key: "create", suffix: "" },
  ] };
  const refs = new Map([["modrinth:mod:create", "abcd1234"], ["curseforge:mod:create", "100"]]);
  writeNames(path, [], refs);
  writeNames(path, [item, item], refs);
  using database = new DatabaseSync(path, { readOnly: true });
  assert.deepEqual(database.prepare("SELECT zh, en, abbreviations FROM name").get(),
    Object.assign(Object.create(null) as Record<string, string>, { zh: "机械动力", en: "Create", abbreviations: "C" }));
  assert.deepEqual(database.prepare("SELECT reference FROM project ORDER BY reference").all().map(row => row.reference),
    ["curseforge:100", "modrinth:abcd1234"]);
  assert.deepEqual(database.prepare("SELECT value FROM tag").all().map(row => row.value), ["优化"]);
  assert.equal(database.prepare("SELECT COUNT(*) AS total FROM project_pair").get()?.total, 1);
  assert.equal(chineseTag("优化"), true);
  assert.equal(chineseTag("MCreator"), false);
  assert.equal(chineseTag("Lib"), false);
});

void test("conflicting pairs across entries keep their names but do not become identities", (context) => {
  const directory = mkdtempSync(join(tmpdir(), "content-names-"));
  context.after(() => { rmSync(directory, { recursive: true, force: true }); });
  const path = join(directory, "names.sqlite3");
  const entry = (modern: string, forge: string): Entry => ({
    zh: null, en: forge, abbreviations: null, tags: [], links: [
      { provider: "modrinth", kind: "mod", key: modern, suffix: "" },
      { provider: "curseforge", kind: "mod", key: forge, suffix: "" },
    ],
  });
  const refs = new Map([
    ["modrinth:mod:modern", "abcd1234"], ["modrinth:mod:other", "abcd1235"],
    ["curseforge:mod:first", "100"], ["curseforge:mod:second", "101"],
    ["curseforge:mod:independent", "102"],
  ]);
  writeNames(path, [entry("modern", "first"), entry("modern", "second"), entry("other", "independent")], refs);
  using database = new DatabaseSync(path, { readOnly: true });
  assert.deepEqual(database.prepare("SELECT curseforge_ref FROM project_pair").all().map(row => row.curseforge_ref), ["curseforge:102"]);
  assert.equal(database.prepare("SELECT COUNT(DISTINCT reference) AS total FROM project").get()?.total, refs.size);
});
