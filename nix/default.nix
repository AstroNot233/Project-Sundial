# SPDX-FileCopyrightText: 2026 Axolotl Team
# SPDX-License-Identifier: GPL-3.0-only

# Assembles the artifact set. One file per artifact, because each answers a
# different question: which glibc, which layout, which packaging step.

{
  craneLib,
  lib,
  pkgs,
  pkgsOld,
  toolchain,
}:
let
  common = import ./common.nix { inherit lib; };
  newest = import ./newest.nix {
    inherit
      craneLib
      common
      lib
      pkgs
      ;
  };
  legacy = import ./legacy.nix {
    inherit
      common
      craneLib
      lib
      pkgs
      pkgsOld
      toolchain
      ;
  };
  portable = import ./portable.nix {
    inherit pkgs;
    newest = newest.binary;
    inherit (common) version meta smokeWorker;
  };
  wrapper = import ./wrapper.nix {
    inherit pkgs;
    newest = newest.binary;
    inherit (common) version meta;
  };
  checks = import ./checks.nix {
    legacy = legacy.binary;
    inherit pkgs;
    inherit (common) glibcFloor;
  };
in
{
  bin = {
    legacy = legacy.binary;
    newest = newest.binary;
  };

  packages = {
    axlauncher = wrapper;
    axlauncher-newest-deps = newest.deps;
    axlauncher-legacy = legacy.binary;
    axlauncher-legacy-deps = legacy.deps;
    axlauncher-newest = newest.binary;
    axlauncher-portable = portable;
  };

  checks = checks // {
    axlauncher = wrapper;
    inherit portable;
  };
}
