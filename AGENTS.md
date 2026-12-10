<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Working in Axolotl Launcher

This guide applies to the entire Rust + gpui-kit workspace. Axolotl is a fresh
implementation. Write original code and follow the style of the owning crate.

Within higher-priority constraints, the user's explicit task instructions take precedence over skill and project-file guidelines.
Write all agent-facing documentation in English.

See [.agents/AGENTS.md](.agents/AGENTS.md) for agent documentation and temporary work.

## Start here

1. Run `git status --short --branch` from the repository root. Preserve existing
   work when editing a shared checkout.
2. Identify the owner and existing API in the [crate boundaries](.agents/docs/crates.md)
   before adding a capability or dependency. For a first build, follow [CONTRIBUTING.md](CONTRIBUTING.md#requirements)
   and run `pnpm install --frozen-lockfile`. The Rust pin is in
   [rust-toolchain.toml](rust-toolchain.toml). Node and pnpm requirements are in
   [package.json](package.json). For cross-crate navigation, the optional local
   CodeGraph index in [CONTRIBUTING.md](CONTRIBUTING.md#code-graph) answers
   caller and impact questions without a file-by-file search. The
   [event-subscription model v2](docs/architecture/event-model.md) is normative
   for command entry, pipeline finalization and frontend subscriptions.
3. Before editing, search for the target's callers with `rg` and read the
   surrounding code.

For task-specific guidance, start from the [skills index](.agents/skills/README.md).

## Where changes belong

Keep tests under `tests/` and mirror the path to the source. Follow the
layout and module rules in [tests/AGENTS.md](tests/AGENTS.md).

Each resource has an owner. Use its existing API or SPI port. Only the owner
may introduce direct resource access. Route desktop installation and launch
through the typed services in `axlauncher_core::desktop`; the frontend owns
UI tasks, not provider dispatch or persistence.
The [crate boundaries](.agents/docs/crates.md) define the allowed dependencies,
resource access and narrow shared helpers. If a proposed improvement crosses
a boundary, follow the [approval process](.agents/docs/crates.md#proposing-a-boundary-change).
Follow the [filesystem path policy](.agents/docs/filesystem-paths.md) for new
path configuration and launcher-managed layouts; use the storage APIs instead
of building those paths at call sites.

Keep domain and SPI independent of implementations, core independent of UI,
and platform entry points thin. Declare
new dependencies in the root workspace and inherit them in the consuming crate.
New crates inherit workspace lints, Rust version and licence. Upgrade gpui-kit
and its pinned gpui-pre together.

Never create a file with a `mod.rs` path; use `src/some_module.rs` instead of
`src/some_module/mod.rs`. UI work follows the [gpui-kit
skill](.agents/skills/gpui-kit/SKILL.md) Coding Guides; where that skill is
silent, the upstream Zed GPUI guide in
[.agents/docs/zed-rules.md](.agents/docs/zed-rules.md) applies as reference,
because gpui-kit tracks Zed's `crates/gpui`.

**Launcher data.** Axolotl reads and writes its own managed launcher schema.
The modpack plugin may read a user-selected MultiMC instance export ZIP as a
distribution input, and it writes a `.mrpack` or CurseForge archive from a
launcher-managed workspace instance. Its writer receives already classified
files and an output sink, so catalog lookups, hashing and the instance tree stay
in Core. Converting installed foreign instances, launcher settings or custom
launch components belongs in an independent tool. An unknown profile
`schema_version` must yield `DiscoveryError::UnsupportedSchema`. Native instance
discovery records an unsupported sidecar schema as `SettingsState::Unsupported`.
See the [path policy](tests/tests/external_formats.rs),
[profile tests](tests/backend/owners/state/src/profile.rs) and
[native sidecar tests](tests/backend/owners/minecraft_instances/src/sidecar.rs).
For Minecraft's own manifests, [game format notes](docs/game-format-changes.md)
explain which fields select each launch path.

## Engineering discipline

These rules decide what gets built and what gets deleted. They outrank a
habit carried over from another project.

See the [engineering principles spec](docs/engineering-principles.md) for
first-principles redesign, subtract-before-add, and premise-checking.

1. **No backward compatibility.** Delete what is obsolete. Do not add a
   compatibility layer, a migration script or a fallback path. Where a
   compatibility branch is required (for an active launcher schema transition or
   an upstream historical game, loader, modpack or API format), isolate it and
   mark it with `#[compat(reason = "...", remove_when = "...")]` from
   `axlauncher_attributes`.
2. **Simplest implementation that meets the need.** No preventive abstraction
   and no configuration layer kept for a use case that does not exist yet.
3. **Grow in layers.** Get a minimal end-to-end path working, then add to it.
   Never dismantle something that works today because complexity is expected
   later.
4. **Keep components modular and concerns separate.**
5. **Prefer a maintained third-party library.** Do not rewrite what a mature
   library already does well without a specific reason.
6. **Survey what the current dependencies already provide** before adding a
   crate or writing it yourself. Do not assume a library lacks the capability.
7. **Architect for the long term.** A stopgap accepted as temporary is not an
   option.
8. **Study how mature products solve the same problem** and use a proven
   pattern instead of inventing one.

## Code and review

- Express constraints with types or lints. Where those cannot carry a rule,
  write a test. Make CI fail on violations and wire new tooling into an actual task.
- Tag every compatibility branch in production Rust with
  `#[compat(reason = "...", remove_when = "...")]` (plus optional `issue = "AXL-..."`)
  on its owning item (`fn`, `struct`, `enum`, inline `mod`, `const`, `impl`), or place
  `#[compat_scope]` above `#[derive(...)]` on the enclosing item to mark a
  `struct` field, `enum` variant or `match` arm. Never alias `compat` or
  `compat_scope` in `use` declarations. Every marker counts toward the
  `compat_branches` ceiling in `tests/ci-ratchet.toml` and is checked by
  [compatibility branch policy](tests/tests/external_formats.rs). Operational
  resilience (network retries, mirror failover, OS fallback) and same-schema
  unknown-field envelopes (`extra`) do not take `#[compat]`.
- Give each function one job, prefer early returns, use meaningful names and
  name magic numbers. Remove dead code. Reserve comments for non-obvious reasons
  or external constraints. Give doc comments a meaningful opening, as checked
  by the [comment policy](tests/tests/comment_policy.rs).
- Prioritize correctness and clarity over speed. Avoid panicking calls such as
  `unwrap()` and indexing that can run out of bounds; propagate errors with
  `?`. Never discard an error with `let _ =`: propagate it, log it, or handle
  it explicitly with `match` or `if let Err(...)`. Async failures must reach
  the UI layer as meaningful feedback. Avoid creative additions unless
  explicitly requested.
- Keep functions within 60 lines and nesting within three levels. Split tracked
  code files over 500 lines by role, including tests. Explain lint suppressions.
  Workspace lints cover unsafe code, `dbg!`, `todo!` and placeholder names.
  See [Clippy thresholds](clippy.toml) and [workspace lints](Cargo.toml).
- Keep modules deep and interfaces narrow. Run `pnpm architecture` to check
  them with `deslop-please`. The CI gate covers the Linux host target with
  default features. Fix findings at their cause and remove resolved debt from
  `.deslop-please.allow`, including access from modules that no longer use a
  leaked field. The baseline is reserved for debt that existed when the check
  was introduced.
- Write scripts in strippable TypeScript. Keep machine paths, credentials, and
  logs out of the repository. For registry access see the
  [mirror instructions](CONTRIBUTING.md#cargo-registry-mirrors) and preserve
  the resolved lockfile.

## Pull request hygiene

When an agent opens or updates a pull request: use a clear, correctly
capitalized, imperative title without a conventional-commit prefix or
trailing punctuation; that convention belongs to commit subjects. When one
crate is the clear scope, prefix the title with its name, for example
`axlauncher_ui: Fix crash in project panel`. Finish the body with a
`Release Notes:` section and a blank line, holding exactly one bullet:
`- Added ...`, `- Fixed ...` or `- Improved ...` for user-visible changes,
or `- N/A` for non-user-facing changes.

## Verification

During development, target the change. For example, use
`cargo nextest run -p axlauncher_state` for persistence,
`cargo nextest run -p axlauncher_policy_tests` for SPI and repository contracts,
or `pnpm test:scripts` for scripts.

Run `pnpm ratchet:check` after changes that can affect tracked metrics,
including adding tests. Stage new files before measuring because the ratchet
counts Git-tracked files. An improvement also fails CI until you run
`pnpm ratchet:update` and include the updated `tests/ci-ratchet.toml` in the
same change. Fix regressions at the source. Use `--allow-debt` only with
explicit owner approval.

Before reporting completion, run the following from the repository root.
Report any check that failed or could not run and give the reason.

```sh
cargo fmt --all --check
node scripts/desktop.ts exec cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
node scripts/desktop.ts exec cargo nextest run --workspace --locked
cargo shear
cargo deny check
typos
tombi format --check
tombi lint
reuse lint
```

`pnpm check` also runs workspace Nextest, script checks and hooks.

## Commits

Use an English Conventional Commit with an imperative subject and no trailing
period. Use `feat`, `fix`, `refactor`, `docs`, `build`, `ci`, `test` or `chore`.
Include a DCO `Signed-off-by` and an `Assisted-by` trailer for agent
contributions. Reserve `Co-authored-by`, `Reviewed-by` and `Tested-by` for
actual human work. Automation accounts are not co-authors.
Keep [prek hooks](CONTRIBUTING.md#git-hooks) enabled. Fix a failing check at
its source. If the hook itself is wrong, fix `prek.toml` in the same commit.

## Rules hygiene

The agent guides are read by every session, so they stay high-signal: rules
are traps to avoid, not maps to follow. Avoid architectural descriptions
(module layout, data flow, key types); they go stale fast and the agent can
gather them by reading the code.

A new rule must be non-obvious, repeatedly encountered and specific enough
to act on. A rule that applies to a single crate belongs in that crate's
documentation, not the root guide. No drive-by additions: surface suggested
guide changes as "Suggested AGENTS.md additions" in the PR description with
the proposed text, and add or remove a rule in a change that states the
reason in the commit message.
