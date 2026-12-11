// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use Provider::{BbsMc, CurseForge, Modrinth};

#[test]
fn search_sources_follow_the_content_type() {
    use ProjectKind::*;

    for (kind, expected) in [
        (Modpack, &[Modrinth, CurseForge, BbsMc][..]),
        (Mod, &[Modrinth, CurseForge][..]),
        (ResourcePack, &[Modrinth, CurseForge][..]),
        (Shader, &[Modrinth, CurseForge][..]),
        (DataPack, &[Modrinth, CurseForge][..]),
        (Plugin, &[Modrinth, CurseForge][..]),
        (World, &[CurseForge][..]),
        (Customization, &[CurseForge][..]),
        (AddOn, &[CurseForge][..]),
    ] {
        let actual: Vec<_> = sources_for(SearchScope::All, kind, false, true)
            .map(|(provider, _)| provider)
            .collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn instance_scope_excludes_bbsmc_and_marks_missing_curseforge_key() {
    let instance: Vec<_> =
        sources_for(SearchScope::All, ProjectKind::Modpack, true, false).collect();
    assert_eq!(
        instance,
        [
            (Modrinth, SourceStatus::Ok),
            (CurseForge, SourceStatus::Skipped(SkipReason::MissingApiKey))
        ]
    );
    assert!(
        sources_for(SearchScope::Only(BbsMc), ProjectKind::Modpack, true, true)
            .next()
            .is_none()
    );
}
