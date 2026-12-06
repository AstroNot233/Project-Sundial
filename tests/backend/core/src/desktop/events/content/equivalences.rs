// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_domain::content::Platform;

#[test]
fn a_conflict_between_pair_sources_cannot_merge_variants() {
    let modern = ProjectRef::new(Platform::Modrinth, "modern");
    let standalone = ProjectRef::new(Platform::Modrinth, "standalone");
    let forge = ProjectRef::new(Platform::CurseForge, 1);
    let variant = ProjectRef::new(Platform::CurseForge, 2);
    let independent = (standalone, ProjectRef::new(Platform::CurseForge, 3));
    assert_eq!(
        unambiguous_pairs(vec![
            (modern.clone(), forge),
            (modern, variant),
            independent.clone(),
            independent.clone(),
        ]),
        [independent],
    );
}
