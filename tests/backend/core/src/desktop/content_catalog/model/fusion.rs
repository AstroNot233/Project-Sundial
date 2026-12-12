// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::content_catalog::Provider::{BbsMc, CurseForge, Modrinth};
use crate::desktop::content_catalog::aggregate::tests::project;

#[test]
fn rrf_adds_global_reciprocal_ranks_and_breaks_ties_by_source() {
    let lists = [
        RankedWindow {
            source: 0,
            offset: 16,
            items: vec![project(Modrinth, "twice", 0), project(Modrinth, "local", 0)],
        },
        RankedWindow {
            source: 1,
            offset: 17,
            items: vec![
                project(Modrinth, "modern", 0),
                project(Modrinth, "twice", 0),
            ],
        },
        RankedWindow {
            source: 2,
            offset: 17,
            items: vec![project(CurseForge, "forge", 0)],
        },
        RankedWindow {
            source: 3,
            offset: 16,
            items: vec![project(BbsMc, "bbs", 0)],
        },
    ];
    let items = rrf_window(lists, &PairMap::default());
    assert_eq!(
        items.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        ["twice", "bbs", "local", "modern", "forge"]
    );
}

#[test]
fn downloads_wait_for_every_live_head_and_merge_raw_counts() {
    let mut queues = [
        VecDeque::from([project(Modrinth, "local", 20)]),
        VecDeque::from([project(Modrinth, "modern", 30)]),
        VecDeque::new(),
    ];
    let index = |index: &usize| *index;
    assert!(
        matches!(kway_take(&mut queues, [0, 1], index), Take::Refill(sources) if sources == [1])
    );
    queues[2].push_back(project(CurseForge, "forge", 31));
    for expected in ["forge", "modern", "local"] {
        assert!(
            matches!(kway_take(&mut queues, [], index), Take::Item(project) if project.id == expected)
        );
    }
    assert!(matches!(kway_take(&mut queues, [], index), Take::Done));
}
