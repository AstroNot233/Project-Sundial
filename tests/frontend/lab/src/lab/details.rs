// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_core::desktop::seed_map::{Feature, Part};
use axlauncher_ui::{WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

fn fixture() -> Layout {
    Layout {
        parts: vec![Part {
            name: "SHPR".into(),
            min: [-16, 20, 25],
            max: [-4, 28, 42],
            portal: true,
            eyes: Some(2),
        }],
        blocks: Vec::new(),
        chests: vec![[-12, 37]],
        partial: false,
        relative_height: true,
        insight: axlauncher_core::desktop::seed_map::structure::Insight::default(),
    }
}

#[test]
fn inspector_draws_both_modes_projects_into_map_and_closes() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, lab) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    let marker = Marker {
        kind: Feature::Stronghold,
        at: [-16, 25],
        ship: None,
    };
    let panel = window.update(|window, cx| {
        let inputs = lab.update(cx, |map, cx| map.inspector_inputs(marker, cx));
        let panel = cx.new(|cx| Inspector::pending(inputs, marker, None, cx));
        lab.update(cx, |map, cx| {
            map.bind_inspector(panel.clone(), window, cx);
            cx.notify();
        });
        panel.update(cx, |panel, cx| panel.loaded(Ok(fixture()), cx));
        panel
    });
    window.run_until_parked();
    let first = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let first = panel.read(cx).image.clone().unwrap();
        panel.update(cx, |panel, cx| {
            panel.orbit.plan = true;
            panel.toggle_overlay(cx);
            panel.redraw(cx);
        });
        first
    });
    window.run_until_parked();
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(lab.read(cx).camera.center, [-16., 25.]);
        assert_ne!(
            panel.read(cx).image.as_ref().unwrap().as_bytes(0),
            first.as_bytes(0)
        );
        panel.update(cx, |panel, cx| panel.close(cx));
    });
    window.run_until_parked();
    window.update(|_, cx| {
        assert!(lab.read(cx).details.is_none());
    });
    app.quit();
    Ok(())
}
