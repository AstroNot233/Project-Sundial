# SPDX-FileCopyrightText: 2026 Axolotl Team
# SPDX-License-Identifier: GPL-3.0-only

# The facts that differ per system, keyed by nix system name: adding a platform
# is a table entry here rather than a branch in every module. `systems` in
# `flake.nix` is this set of keys, so the two cannot disagree.
{
  "x86_64-linux" = {
    architecture = "x86_64";
    # Debian spells the two architectures differently from everyone else.
    debianArchitecture = "amd64";
    # A distribution installs the loader at this name and at this path.
    loaderName = "ld-linux-x86-64.so.2";
    interpreter = "/lib64/ld-linux-x86-64.so.2";
    # Cargo names its linker variable after the target triple.
    cargoTarget = "X86_64_UNKNOWN_LINUX_GNU";
  };

  "aarch64-linux" = {
    architecture = "aarch64";
    debianArchitecture = "arm64";
    loaderName = "ld-linux-aarch64.so.1";
    interpreter = "/lib/ld-linux-aarch64.so.1";
    cargoTarget = "AARCH64_UNKNOWN_LINUX_GNU";
  };
}
