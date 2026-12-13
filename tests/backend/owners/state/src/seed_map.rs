// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::test_support::TempRoot;

#[test]
fn revisiting_a_seed_moves_it_first_and_keeps_its_markers() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let entry = |seed: &str| SeedEntry::new(seed.into(), "1.21.1".into(), SeedSource::Manual);
    update(&data, |history| {
        history.visit(entry("1"));
        history.visit(entry("2"));
        let saved = history.entry_mut("1").unwrap();
        saved.markers.push(SavedMarker {
            name: "Base".into(),
            color: 0x22c55e,
            dimension: 0,
            x: -10,
            z: 20,
        });
    })
    .unwrap();
    let (_, history) = update(&data, |history| history.visit(entry("1"))).unwrap();
    assert_eq!(load(&data).unwrap(), history);
    let seeds = history
        .entries
        .iter()
        .map(|e| e.seed.as_str())
        .collect::<Vec<_>>();
    assert_eq!(seeds, ["1", "2"]);
    assert_eq!(history.entries[0].markers[0].name, "Base");
}

#[test]
fn history_is_bounded_and_refuses_an_unknown_schema() {
    let root = TempRoot::new();
    let data = DataDir::isolated(root.path()).unwrap();
    let (_, history) = update(&data, |history| {
        for seed in 0..=HISTORY_LIMIT {
            history.visit(SeedEntry::new(
                seed.to_string(),
                "26.2".into(),
                SeedSource::Random,
            ));
        }
    })
    .unwrap();
    assert_eq!(history.entries.len(), HISTORY_LIMIT);
    assert_eq!(history.entries[0].seed, HISTORY_LIMIT.to_string());
    std::fs::write(data.document(Document::SeedMap), r#"{"schema_version":9}"#).unwrap();
    assert!(matches!(
        load(&data),
        Err(SeedHistoryError::RefusedSchema { found: 9, .. })
    ));
}
