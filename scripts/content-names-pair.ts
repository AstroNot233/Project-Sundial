// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import type { Kind, Link } from "./content-names-urls.ts";
import { lookupKey } from "./content-names-urls.ts";

export type Resolution = ReadonlyMap<string, string | null>;
export interface Pair {
  modern: string;
  forge: string;
  confidence: "curated" | "verified";
}

interface ResolvedLink {
  id: string | null;
  suffix: string;
}

export function pairLinks(links: readonly Link[], resolutions: Resolution): Pair[] {
  const kinds = new Set(links.map((link) => link.kind));
  return [...kinds].flatMap((kind) => pairKind(links, resolutions, kind));
}

function pairKind(links: readonly Link[], resolutions: Resolution, kind: Kind): Pair[] {
  const modern = resolvedLinks(links, resolutions, "modrinth", kind);
  const forge = resolvedLinks(links, resolutions, "curseforge", kind);
  if (modern.length === 1 && forge.length === 1 && modern[0]?.id && forge[0]?.id) {
    return [pair(modern[0].id, forge[0].id)];
  }
  return modern.flatMap((link) => {
    if (!link.id || !link.suffix || modern.filter((other) => link.suffix === other.suffix).length !== 1) return [];
    const matches = forge.filter((other) => link.suffix === other.suffix);
    return matches.length === 1 && matches[0]?.id ? [pair(link.id, matches[0].id)] : [];
  });
}

function pair(modern: string, forge: string): Pair {
  return { modern, forge, confidence: "curated" };
}

function resolvedLinks(links: readonly Link[], resolutions: Resolution, provider: Link["provider"], kind: Kind): ResolvedLink[] {
  const resolved = new Map<string, ResolvedLink>();
  for (const link of links) {
    if (link.provider !== provider || link.kind !== kind) continue;
    const id = resolutions.get(lookupKey(link)) ?? null;
    const key = id ? `id:${id}` : `unresolved:${link.key}`;
    const suffix = link.suffix.replace(/(?<=\S)\s+\d+(?:\.\d+)+\+?$/u, "");
    const existing = resolved.get(key);
    if (!existing?.suffix) resolved.set(key, { id, suffix });
  }
  return [...resolved.values()];
}

export function verifyPair(pair: Pair, modern: ReadonlySet<string>, forge: Iterable<string>): Pair {
  const verified = [...forge].some((hash) => /^[\da-f]{40}$/iu.test(hash) && modern.has(hash.toLowerCase()));
  return verified ? { ...pair, confidence: "verified" } : pair;
}
