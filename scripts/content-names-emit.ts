// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { writeFileSync } from "node:fs";
import { lookupKey } from "./content-names-urls.ts";
import type { Link } from "./content-names-urls.ts";
import { pairLinks } from "./content-names-pair.ts";
import type { Resolution } from "./content-names-pair.ts";

const maxOutputBytes = 3_500_000;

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

export function namesTsv(entries: Iterable<Entry>, resolutions: Resolution): string {
  const rows = new Set<string>();
  for (const entry of entries) {
    const refs = entry.links.flatMap((link) => {
      const id = resolutions.get(lookupKey(link));
      return id ? [`${link.provider}:${id}`] : [];
    });
    if (refs.length === 0) continue;
    const pairs = pairLinks(entry.links, resolutions).map((pair) => `${pair.modern}:${pair.forge}:${pair.confidence}`);
    rows.add([
      clean(entry.zh), clean(entry.en), clean(entry.abbreviations), list(entry.tags), list(refs), list(pairs),
    ].join("\t"));
  }
  const output = "zh\ten\tabbr\ttags\tprojects\tpairs\n" + [...rows].sort().join("\n") + "\n";
  if (Buffer.byteLength(output) > maxOutputBytes) throw new Error("Content names exceed the 3.5 MB limit");
  return output;
}

function clean(value: string | null): string {
  return value?.replace(/[\t\r\n]+/gu, " ").trim() ?? "";
}

function list(values: readonly string[]): string {
  return [...new Set(values.map((value) => clean(value).replaceAll("|", " ")).filter(Boolean))].sort().join("|");
}

export function writeNames(path: string, entries: Iterable<Entry>, resolutions: Resolution): void {
  writeFileSync(path, namesTsv(entries, resolutions), { encoding: "utf8" });
}
