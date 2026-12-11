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

fn candidate(id: &str, hashes: &[&str]) -> (String, Vec<String>) {
    (
        id.into(),
        hashes.iter().map(|hash| (*hash).into()).collect(),
    )
}

#[test]
fn hash_pair_accepts_one_project_even_when_several_files_match() {
    let candidates = vec![candidate("42", &["first", "second", "missing"])];
    let matches = [
        ("first".into(), "sodium".into()),
        ("second".into(), "sodium".into()),
    ]
    .into();
    let (modern, forge) = refs();
    assert_eq!(
        accept_hash_pairs(&candidates, &matches, &PairMap::default()),
        [(modern.project_ref().unwrap(), forge.project_ref().unwrap())]
    );
}

#[test]
fn hash_pairs_reject_ambiguous_projects_and_shared_claims() {
    let matches = [
        ("first".into(), "sodium".into()),
        ("second".into(), "iris".into()),
    ]
    .into();
    let ambiguous = vec![
        candidate("42", &["first", "second"]),
        candidate("43", &["first"]),
    ];
    assert!(accept_hash_pairs(&ambiguous, &matches, &PairMap::default()).is_empty());
    let conflict = vec![candidate("42", &["first"]), candidate("43", &["first"])];
    assert!(accept_hash_pairs(&conflict, &matches, &PairMap::default()).is_empty());
}

#[test]
fn known_pairs_are_preserved_and_bbsmc_keeps_its_own_identity() {
    let (modern, forge) = refs();
    let known =
        PairMap::from_pairs(&[(modern.project_ref().unwrap(), forge.project_ref().unwrap())]);
    let candidates = vec![candidate("43", &["first"]), candidate("42", &["second"])];
    let matches = [
        ("first".into(), "sodium".into()),
        ("second".into(), "iris".into()),
    ]
    .into();
    assert!(accept_hash_pairs(&candidates, &matches, &known).is_empty());
    assert_eq!(known.identity(&forge), &modern);
    assert_eq!(known.counterpart(&modern), Some(&forge));
    let unrelated = SourceRef(BbsMc, "sodium".into());
    assert!(known.counterpart(&unrelated).is_none());
    assert_eq!(known.identity(&unrelated), &unrelated);
}
