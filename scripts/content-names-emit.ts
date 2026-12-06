// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { mkdtempSync, readFileSync, renameSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { lookupKey } from "./content-names-urls.ts";
import type { Link } from "./content-names-urls.ts";
import { pairLinks } from "./content-names-pair.ts";
import type { Resolution } from "./content-names-pair.ts";

const schema = new URL("../backend/owners/content/content_names/data/schema.sql", import.meta.url);

export interface Entry {
  zh: string | null;
  en: string | null;
  abbreviations: string | null;
  tags: string[];
  links: Link[];
}

export function chineseTag(value: string): boolean {
  return !["mcreator", "lib"].includes(value.toLowerCase()) && /\p{Script=Han}/u.test(value);
}

export function writeNames(path: string, entries: Iterable<Entry>, resolutions: Resolution): void {
  const staging = mkdtempSync(join(dirname(path), ".content-names-"));
  try {
    const output = join(staging, "names.sqlite3");
    buildDatabase(output, entries, resolutions);
    renameSync(output, path);
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}

function buildDatabase(path: string, entries: Iterable<Entry>, resolutions: Resolution): void {
  const database = new DatabaseSync(path);
  try {
    database.exec(readFileSync(schema, "utf8"));
    database.exec("BEGIN IMMEDIATE");
    insertEntries(database, entries, resolutions);
    database.exec("COMMIT; VACUUM");
  } finally {
    database.close();
  }
}

function insertEntries(database: DatabaseSync, entries: Iterable<Entry>, resolutions: Resolution): void {
  const name = database.prepare("INSERT INTO name(zh, en, abbreviations) VALUES (?, ?, ?)");
  const project = database.prepare("INSERT INTO project VALUES (?, ?)");
  const tag = database.prepare("INSERT INTO tag VALUES (?, ?)");
  database.exec(`CREATE TEMP TABLE candidate_pair (
    modern TEXT NOT NULL, forge TEXT NOT NULL, PRIMARY KEY (modern, forge)
  ) WITHOUT ROWID`);
  const pair = database.prepare("INSERT OR IGNORE INTO candidate_pair VALUES (?, ?)");
  const seen = new Set<string>();
  for (const entry of entries) {
    const references = [...new Set(entry.links.flatMap((link) => {
      const id = resolutions.get(lookupKey(link));
      return id ? [`${link.provider}:${id}`] : [];
    }))].sort();
    if (references.length === 0) continue;
    const names = [clean(entry.zh), clean(entry.en), clean(entry.abbreviations)];
    const tags = [...new Set(entry.tags.filter(chineseTag).map((value) => clean(value).replaceAll("|", " ")))].sort();
    const key = JSON.stringify([names, tags, references]);
    if (!seen.has(key)) {
      seen.add(key);
      const id = name.run(...names).lastInsertRowid;
      for (const reference of references) project.run(reference, id);
      for (const value of tags) tag.run(id, value);
    }
    for (const item of pairLinks(entry.links, resolutions)) {
      pair.run(`modrinth:${item.modern}`, `curseforge:${item.forge}`);
    }
  }
  // Separate source entries can disagree even when each entry has one match.
  database.exec(`INSERT INTO project_pair
    SELECT modern, forge FROM (
      SELECT modern, forge,
        count(*) OVER (PARTITION BY modern) AS modern_count,
        count(*) OVER (PARTITION BY forge) AS forge_count
      FROM candidate_pair
    ) WHERE modern_count = 1 AND forge_count = 1`);
}

function clean(value: string | null): string {
  return value?.replace(/[\t\r\n]+/gu, " ").trim() ?? "";
}
