// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { existsSync, mkdirSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";
import { chineseTag, writeNames } from "./content-names-emit.ts";
import type { Entry } from "./content-names-emit.ts";
import { readCache, resolveLinks } from "./content-names-resolve.ts";
import { readLink } from "./content-names-urls.ts";

const minimumTagFrequency = 50;

interface ModRow { id: number; zh: string | null; en: string | null; abbreviations: string | null }
interface LinkRow { id: number; url: string; tooltip: string | null }
interface TagRow { id: number; value: string }

function load(file: string): Entry[] {
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    const mods = db.prepare("SELECT class_id AS id, name_zh_cn AS zh, name_en AS en, abbreviation AS abbreviations FROM mods ORDER BY class_id");
    const entries = new Map((mods.all() as unknown as ModRow[]).map((row) => [row.id, fromRow(row)]));
    const links = db.prepare("SELECT class_id AS id, url, tooltip FROM mod_related_links WHERE url IS NOT NULL ORDER BY class_id, position");
    for (const row of links.iterate() as unknown as Iterable<LinkRow>) {
      const link = readLink(row.url, row.tooltip);
      if (link) entries.get(row.id)?.links.push(link);
    }
    const tags = db.prepare(`SELECT class_id AS id, value FROM mod_tags WHERE value IN (
      SELECT value FROM mod_tags GROUP BY value HAVING COUNT(DISTINCT class_id) >= ?
    ) ORDER BY class_id, position`);
    for (const row of tags.iterate(minimumTagFrequency) as unknown as Iterable<TagRow>) {
      if (chineseTag(row.value)) entries.get(row.id)?.tags.push(row.value);
    }
    return [...entries.values()].filter((entry) => entry.links.length > 0);
  } finally {
    db.close();
  }
}

function fromRow({ zh, en, abbreviations }: ModRow): Entry {
  return { zh, en, abbreviations, tags: [], links: [] };
}

function outsideRepository(path: string): boolean {
  const repository = resolve(import.meta.dirname, "..");
  const fromRoot = relative(repository, path);
  return isAbsolute(fromRoot) || fromRoot === ".." || fromRoot.startsWith(`..${sep}`);
}

async function main(): Promise<void> {
  const { positionals, values } = parseArgs({
    allowPositionals: true,
    options: { work: { type: "string" }, out: { type: "string" }, "cached-only": { type: "boolean" } },
  });
  const [db] = positionals;
  if (!db || positionals.length !== 1 || !values.work || !values.out) {
    throw new Error("Usage: node --env-file-if-exists=.env scripts/content-names.ts <db> --work <dir> --out <file.sqlite3> [--cached-only]");
  }
  const work = resolve(values.work);
  const output = resolve(values.out);
  if (!outsideRepository(work)) throw new Error("The resumable cache must be outside the repository");
  if (!output.endsWith(".sqlite3")) throw new Error("The output filename must end in .sqlite3");
  if (existsSync(output) && realpathSync.native(output) === realpathSync.native(db)) {
    throw new Error("The output must differ from the source database");
  }
  mkdirSync(work, { recursive: true });
  const entries = load(db);
  const cache = join(work, "resolutions.jsonl");
  const links = entries.flatMap((entry) => entry.links);
  const resolutions = values["cached-only"] ? readCache(cache) : await resolveLinks(links, cache, process.env.CURSEFORGE_API_KEY ?? "");
  mkdirSync(dirname(output), { recursive: true });
  writeNames(output, entries, resolutions);
  console.log(`Processed ${String(entries.length)} source entries and ${String(resolutions.size)} unique provider references.`);
}

if (import.meta.main) await main();
