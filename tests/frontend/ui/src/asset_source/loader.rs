// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn stored_loader_kinds_pick_their_drawn_marks() {
    assert_eq!(LoaderMark::for_kind("fabric"), Some(LoaderMark::Fabric));
    assert_eq!(
        LoaderMark::for_kind("Legacy-Fabric"),
        Some(LoaderMark::Fabric)
    );
    assert_eq!(LoaderMark::for_kind(" forge "), Some(LoaderMark::Forge));
    assert_eq!(LoaderMark::for_kind("NeoForge"), Some(LoaderMark::NeoForge));
    assert_eq!(LoaderMark::for_kind("quilt"), None);
    assert_eq!(LoaderMark::for_kind("vanilla"), None);
}

#[test]
fn forge_switches_its_anvil_tone_with_the_theme() {
    let dark = LoaderMark::Forge.image(Palette::Dark);
    let light = LoaderMark::Forge.image(Palette::Light);
    assert_ne!(dark.bytes(), light.bytes());
    assert_eq!(
        LoaderMark::Fabric.image(Palette::Dark).bytes(),
        LoaderMark::Fabric.image(Palette::Light).bytes()
    );
}
