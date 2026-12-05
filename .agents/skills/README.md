<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Repository skills

These skills give contributors and coding agents task-specific guidance that is
too detailed for the root [agent guide](../../AGENTS.md). Read a skill's
`SKILL.md` before starting work that matches it, and resolve relative links from
that skill's directory.

## Available skills

| Skill | Use it for | Origin |
| --- | --- | --- |
| [`cargo-workflows`](cargo-workflows/SKILL.md) | Cargo lockfile policy, dependency updates, feature resolution, nextest, cross builds, MSRV and toolchain changes | Upstream [po4yka/rust-skills](https://github.com/po4yka/rust-skills/tree/d9ab525a6566b687980d3b4c05b97a197802876a/skills/cargo-workflows); present at the intake base commit |
| [`gpui-kit`](gpui-kit/SKILL.md) | Building or changing GPUI Kit views, components, state, actions, async work and tests | Upstream [longbridge/gpui-kit v0.10.0](https://github.com/longbridge/gpui-kit/tree/v0.10.0/skills/gpui-kit); present at the intake base commit |
| [`gpui-kit-design-guides`](gpui-kit-design-guides/SKILL.md) | Design rules for screens, layout, color, typography, interaction states, overlays and interface copy | Upstream [longbridge/gpui-kit v0.10.0](https://github.com/longbridge/gpui-kit/tree/v0.10.0/skills/gpui-kit-design-guides); present at the intake base commit |
| [`turborepo`](turborepo/SKILL.md) | Turbo task configuration, filtering, caching, environment variables and CI | Owner's local `magpie-skills/.skills/turborepo`; added in this intake |

## Selection rationale

- `cargo-workflows` matches the Rust workspace: `Cargo.lock` is committed,
  `rust-toolchain.toml` pins the toolchain, and CI runs `cargo nextest`.
- `gpui-kit` matches `frontend/ui`, which depends on the workspace `gpui-kit` crate
  and re-exports `gpui_kit` for the desktop frontend.
- `gpui-kit-design-guides` is the normative companion to `gpui-kit`. The root
  guide points UI work at the `gpui-kit` skill, which requires the Design
  Guides for visible surfaces.
- `turborepo` matches the pnpm workspace and `scripts/turbo.ts`, which drive
  `turbo run` for the platform build and development shells. Workspace lint and
  test tasks run directly against Cargo.

## Candidates not included

- `webapp-testing`: the repository has no web, Playwright, Puppeteer or
  WebDriver surface.
- `refactoring-ui` and `ui-ux-pro-max`: `frontend/ui` is a Rust GPUI crate, not a
  web UI library.
- `orchestration`: the repository does not document an Orca worker workflow for
  contributors.
- Marketing, presentation and document skills do not serve this codebase.

## Intake record

- Sync date: 2026-12-02 UTC (2026-12-03 Asia/Shanghai)
- Intake base: `84139ebaac711eed986e0bc6f555c1bb6567dd20` (`origin/main`)
- Delivery branch: `docs/repo-skills-intake`
- Folder sizes: `cargo-workflows` 55,394 bytes; `gpui-kit` 313,191 bytes;
  `gpui-kit-design-guides` 55,787 bytes; `turborepo` 1,160 bytes. The complete
  `.agents/skills` tree is about 431 KB across 40 files.

## Pruning and repairs

- `turborepo` has no supporting files in its source folder, so only `SKILL.md`
  was copied.
- The existing GPUI skills keep every reference file they use. Six site-root
  SVG image tags were removed because those assets are not part of the skill
  folders, and eight broken relative references were repaired so they resolve
  inside `.agents/skills`.
- `cargo-workflows` is unchanged from the intake base commit.
- No machine-specific paths, local-only URLs, credentials or other environment
  details were found in the copied skill files. Upstream attribution names are
  retained in `COPYING.md`.

## Refreshing a skill

1. Copy `SKILL.md` and only the files it references from the owner's local
   `magpie-skills/.skills/<name>` folder or the upstream tag recorded in
   [`COPYING.md`](COPYING.md).
2. Rewrite cross-skill links so they resolve inside `.agents/skills`, and drop
   references to site assets that are not copied.
3. Diff the result against the previous copy and check for machine paths,
   personal data, local URLs and secrets.
4. Update the sync date and intake base above, then run `pnpm spell`,
   `pnpm toml:check`, `pnpm reuse` and `pnpm file-length`.

## Licensing

Copyright and licence details are in [`COPYING.md`](COPYING.md). The
`turborepo` source declared no licence or copyright holder. It is included
with the repository owner's approval in PR #85 under the repository's
GPL-3.0-only licence, as recorded in `COPYING.md` and
[`REUSE.toml`](../../REUSE.toml).
