// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

export type Provider = "modrinth" | "curseforge";
export type Kind = "mod" | "resourcepack" | "shader" | "datapack" | "modpack";

export interface Link {
  provider: Provider;
  kind: Kind;
  key: string;
  suffix: string;
}

const modernKinds: Partial<Record<string, Kind>> = {
  mod: "mod", resourcepack: "resourcepack", shader: "shader", datapack: "datapack", modpack: "modpack",
};
const forgeKinds: Partial<Record<string, Kind>> = {
  "mc-mods": "mod", "texture-packs": "resourcepack", shaders: "shader", "data-packs": "datapack", modpacks: "modpack",
};

export const forgeClasses: Record<Kind, number> = {
  mod: 6, resourcepack: 12, shader: 6552, datapack: 6945, modpack: 4471,
};

export function readLink(raw: string, tooltip: string | null): Link | undefined {
  const url = URL.parse(raw.trim());
  if (url?.protocol !== "https:" && url?.protocol !== "http:") return undefined;
  const parts = url.pathname.split("/").filter(Boolean);
  const suffix = tooltip?.replace(/^(modrinth|curseforge)\s*[:：]\s*/iu, "").normalize("NFKC").trim().toLowerCase() ?? "";
  switch (url.hostname) {
    case "modrinth.com":
    case "www.modrinth.com":
      return makeLink("modrinth", modernKinds[parts[0] ?? ""], parts[1], suffix);
    case "curseforge.com":
    case "www.curseforge.com":
      if (parts[0] === "minecraft") return makeLink("curseforge", forgeKinds[parts[1] ?? ""], parts[2], suffix);
      return undefined;
    case "files.xmdhs.com": {
      const id = url.searchParams.get("id");
      if (parts.join("/") !== "curseforge/info" || !id || !/^[1-9]\d{0,9}$/u.test(id)) return undefined;
      return { provider: "curseforge", kind: "mod", key: id, suffix };
    }
    default: return undefined;
  }
}

function makeLink(provider: Provider, kind: Kind | undefined, key: string | undefined, suffix: string): Link | undefined {
  if (!kind || !key || !/^[\w-]+$/u.test(key)) return undefined;
  return { provider, kind, key, suffix };
}

export function lookupKey(link: Link): string {
  return `${link.provider}:${link.kind}:${link.key}`;
}
