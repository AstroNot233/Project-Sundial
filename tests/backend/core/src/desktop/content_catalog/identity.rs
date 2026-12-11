// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use Provider::{BbsMc, CurseForge, Modrinth};

fn refs() -> (SourceRef, SourceRef) {
    (
        SourceRef(Modrinth, "sodium".into()),
        SourceRef(CurseForge, "42".into()),
    )
}

#[test]
fn known_pairs_are_preserved_and_bbsmc_keeps_its_own_identity() {
    let (modern, forge) = refs();
    let known =
        PairMap::from_pairs(&[(modern.project_ref().unwrap(), forge.project_ref().unwrap())]);
    assert_eq!(known.identity(&forge), &modern);
    assert_eq!(known.counterpart(&modern), Some(&forge));
    let unrelated = SourceRef(BbsMc, "sodium".into());
    assert!(known.counterpart(&unrelated).is_none());
    assert_eq!(known.identity(&unrelated), &unrelated);
}
