# SPDX-FileCopyrightText: 2026 Axolotl Team
# SPDX-License-Identifier: GPL-3.0-only

# Which files enter the build, as POSIX regular expressions matched against the
# path relative to the repository root. `builtins.match` anchors the pattern to
# the whole path, so each entry has to account for the entire string; `deny`
# wins over `allow`.
#
# The build reads more than `cargo build` suggests: `include_str!` and
# `include_bytes!` embed data at compile time, and a file this list does not let
# through fails the nix build while a local cargo build still succeeds. Anything
# added to that list of embeds needs a pattern under `allow`.
#
# The dependency stage compiles against `mkDummySrc`, which keeps only the
# manifests and drops everything else, so widening `allow` does not invalidate
# the dependency cache.
{
  allow = [
    # What cargo reads.
    "^Cargo\\.lock$"
    "(.*/)?Cargo\\.toml$"
    "^\\.cargo/config\\.toml$"
    "^.*\\.rs$"

    # What the crates embed.
    "^packaging/icons/.*$"
    "^(apps|platforms)/.*\\.(json|svg|png)$"
  ];

  deny = [
    # Build output and installed JavaScript dependencies: never inputs, and
    # walking them costs more than the whole tree.
    "^target$"
    "^target/.*$"
    "(.*/)?node_modules$"
    "(.*/)?node_modules/.*$"

    # Package manifests for the JavaScript toolchain: nothing in the Rust build
    # reads them, and editing one should not rebuild the workspace.
    "(.*/)?package\\.json$"
  ];
}
