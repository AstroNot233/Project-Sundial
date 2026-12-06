// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { setTimeout } from "node:timers/promises";
import { forgeClasses, lookupKey } from "./content-names-urls.ts";
import type { Link } from "./content-names-urls.ts";

const concurrency = 4;
const batchSize = 100;
const minecraftGame = "432";
const maxForgeId = 0xffff_ffff;
const requestTimeout = 30_000;
const attemptLimit = 3;
const rateLimited = 429;
const badGateway = 502;
const serviceUnavailable = 503;
const gatewayTimeout = 504;
const retryableStatuses = new Set([rateLimited, badGateway, serviceUnavailable, gatewayTimeout]);
const second = 1_000;
const maxRetryWait = 60_000;

interface Row { key: string; id: string | null }
interface ModernProject { id: string; slug: string }
interface ForgeProject { id: number; slug: string; classId?: number }

type Read = typeof fetch;

export async function resolveLinks(links: Iterable<Link>, file: string, apiKey: string, read: Read = fetch): Promise<Map<string, string | null>> {
  const resolutions = readCache(file);
  const missing = new Map([...links].map((link) => [lookupKey(link), link]));
  for (const key of resolutions.keys()) missing.delete(key);
  const modern = [...missing.values()].filter((link) => link.provider === "modrinth");
  const forge = [...missing.values()].filter((link) => link.provider === "curseforge");
  const save = (rows: readonly Row[]): void => {
    if (rows.length === 0) return;
    appendFileSync(file, rows.map((row) => JSON.stringify(row)).join("\n") + "\n");
    for (const { key, id } of rows) resolutions.set(key, id);
  };
  const uniqueModern = [...new Set(modern.map((link) => link.key))];
  const batches = Array.from({ length: Math.ceil(uniqueModern.length / batchSize) }, (_, index) => uniqueModern.slice(index * batchSize, (index + 1) * batchSize));
  for (const batch of batches) save(await resolveModern(modern, batch, read));
  await resolveForge(forge, apiKey, read, save);
  return resolutions;
}

export function readCache(file: string): Map<string, string | null> {
  if (!existsSync(file)) return new Map();
  const rows = readFileSync(file, "utf8").trim().split(/\r?\n/u).filter(Boolean);
  return new Map(rows.map((line) => {
    const row = JSON.parse(line) as Row;
    if (typeof row.key !== "string" || (row.id !== null && typeof row.id !== "string")) throw new Error("Invalid content names cache row");
    return [row.key, row.id];
  }));
}

async function resolveModern(links: readonly Link[], batch: string[], read: Read): Promise<Row[]> {
  const url = new URL("https://api.modrinth.com/v2/projects");
  url.searchParams.set("ids", JSON.stringify(batch));
  const projects = await json<ModernProject[]>(url, { "User-Agent": "AxolotlLauncher/content-names" }, read);
  const ids = new Map(projects.flatMap((project) => [[project.id, project.id], [project.slug.toLowerCase(), project.id]]));
  const keys = new Set(batch);
  return links.filter((link) => keys.has(link.key)).map((link) => ({ key: lookupKey(link), id: ids.get(link.key) ?? ids.get(link.key.toLowerCase()) ?? null }));
}

async function resolveForge(links: Link[], apiKey: string, read: Read, save: (rows: Row[]) => void): Promise<void> {
  const failures: unknown[] = [];
  let next = 0;
  async function worker(): Promise<void> {
    while (failures.length === 0) {
      const link = links[next++];
      if (!link) return;
      try { save([{ key: lookupKey(link), id: await forgeId(link, apiKey, read) }]); }
      catch (error) { failures.push(error); }
    }
  }
  await Promise.all(Array.from({ length: concurrency }, worker));
  if (failures.length > 0) throw failures[0];
}

async function forgeId(link: Link, apiKey: string, read: Read): Promise<string | null> {
  if (/^[1-9]\d*$/u.test(link.key)) return Number(link.key) <= maxForgeId ? link.key : null;
  if (!apiKey) throw new Error("CURSEFORGE_API_KEY is required to resolve CurseForge slugs");
  const url = new URL("https://api.curseforge.com/v1/mods/search");
  const classId = forgeClasses[link.kind];
  url.search = new URLSearchParams({ gameId: minecraftGame, classId: String(classId), slug: link.key, pageSize: "10" }).toString();
  const found = await json<{ data: ForgeProject[] }>(url, { "x-api-key": apiKey }, read);
  const matches = found.data.filter((mod) => mod.slug.toLowerCase() === link.key.toLowerCase() && mod.classId === classId);
  return matches.length === 1 && matches[0] ? String(matches[0].id) : null;
}

async function json<T>(url: URL, headers: Record<string, string>, read: Read): Promise<T> {
  for (let attempt = 0; attempt < attemptLimit; attempt++) {
    const response = await read(url, { headers, signal: AbortSignal.timeout(requestTimeout) });
    if (response.ok) return await response.json() as T;
    if (attempt + 1 === attemptLimit || !retryableStatuses.has(response.status)) {
      throw new Error(`${url.hostname} returned HTTP ${String(response.status)}`);
    }
    const retryAfter = Number(response.headers.get("retry-after"));
    await response.body?.cancel();
    await setTimeout(Math.max(second, Math.min(maxRetryWait, retryAfter * second || 0)));
  }
  throw new Error(`No response from ${url.hostname}`);
}
