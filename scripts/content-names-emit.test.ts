// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import test from "node:test";
import { chineseTag, namesTsv } from "./content-names-emit.ts";
import type { Entry } from "./content-names-emit.ts";

void test("emits only names, allowed tags, references, and pairs", () => {
  const item: Entry = { zh: " 机械动力\n", en: "Create", abbreviations: "C", tags: ["优化", "优化"], links: [
    { provider: "modrinth", kind: "mod", key: "create", suffix: "" },
    { provider: "curseforge", kind: "mod", key: "create", suffix: "" },
  ] };
  const refs = new Map([["modrinth:mod:create", "abcd1234"], ["curseforge:mod:create", "100"]]);
  assert.equal(namesTsv([item, item], refs), "zh\ten\tabbr\ttags\tprojects\tpairs\n机械动力\tCreate\tC\t优化\tcurseforge:100|modrinth:abcd1234\tabcd1234:100:curated\n");
  assert.equal(chineseTag("优化"), true);
  assert.equal(chineseTag("MCreator"), false);
  assert.equal(chineseTag("Lib"), false);
});
