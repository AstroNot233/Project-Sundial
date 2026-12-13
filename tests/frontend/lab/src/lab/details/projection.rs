// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_core::desktop::seed_map::{Block, Part};

#[test]
fn plan_depth_and_cut_follow_world_height() {
    let layout = Layout {
        parts: vec![Part {
            name: "test".into(),
            min: [0, 0, 0],
            max: [0, 1, 0],
            portal: false,
            eyes: None,
        }],
        blocks: vec![
            Block {
                at: [0, 1, 0],
                color: [10, 20, 30],
                part: 0,
            },
            Block {
                at: [0, 0, 0],
                color: [40, 50, 60],
                part: 0,
            },
        ],
        chests: vec![],
        relative_height: false,
        insight: axlauncher_core::desktop::seed_map::structure::Insight::default(),
        partial: false,
    };
    let center = |orbit| {
        let image = render(&layout, orbit);
        let index = ((HEIGHT / 2) * WIDTH + WIDTH / 2) as usize * 4;
        image.as_bytes(0).unwrap()[index..index + 4].to_vec()
    };
    let plan = Orbit {
        plan: true,
        ..Default::default()
    };
    assert_eq!(center(plan), [30, 20, 10, 255]);
    assert_eq!(
        center(Orbit {
            cut: Some(0),
            ..plan
        }),
        [60, 50, 40, 255]
    );
    assert_ne!(
        render(&layout, Orbit::default()).as_bytes(0),
        render(&layout, plan).as_bytes(0)
    );
}
