// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn ambiguous_file_trees_are_refused() {
    for paths in [
        ["Config/a", "config/b"],
        ["\u{e9}/a", "e\u{301}/b"],
        ["config", "config/a"],
        ["config/a", "config"],
        ["config/a", "config/a"],
    ] {
        assert!(check_tree(paths).is_err(), "{paths:?}");
    }
}

#[test]
fn distinct_siblings_can_share_a_directory() {
    assert!(check_tree(["config/a", "config/b", "other/c"]).is_ok());
}

#[test]
fn reserved_destinations_are_refused_at_the_root() {
    assert!(validate(".AXL-RUNTIME/config").is_err());
    assert!(validate("config/.AXL-RUNTIME").is_ok());
    assert!(validate(".axlcache").is_err());
    assert!(validate(".AXLPACK").is_err());
    assert!(validate(".axlpack/config").is_err());
    assert!(validate("config/.axlpack").is_ok());
    assert!(validate(".AXLCACHE/config").is_err());
    assert!(validate("config/.axlcache").is_ok());
    assert!(validate(".AXL-STAGING/mods/file.jar").is_err());
    assert!(validate("config/.axl-staging").is_ok());
    assert!(validate("AXLAUNCHER/instance.json").is_err());
    assert!(validate("files.json").is_ok());
}
