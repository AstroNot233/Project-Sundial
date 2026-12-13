// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_ui::{
    Bounds, ElementId, Modifiers, MouseButton, Palette, WindowOptions, accessibility_snapshots,
    kit, point, px, set_interface_locale, size,
};
use gpui::{TestAppContext, VisualTestContext};

#[test]
fn pointer_anchor_survives_fractional_zoom_near_negative_world_border() {
    let mut camera = Camera {
        center: [-29_900_000.25, 102.75],
        bounds: Bounds::new(point(px(80.), px(140.)), size(px(980.), px(620.))),
        ..Default::default()
    };
    let anchor = point(px(234.), px(421.));
    let before = camera.world(anchor);
    for factor in [1.3, 2., 1.9, 0.8, 100.] {
        camera.zoom(anchor, factor);
    }
    let after = camera.world(anchor);
    assert!((before[0] - after[0]).abs() < 1e-6 && (before[1] - after[1]).abs() < 1e-6);
    assert_eq!(camera.scale, camera::MIN_SCALE);
}

#[test]
fn viewport_is_covered_by_aligned_tiles_at_every_scale() {
    let mut camera = Camera {
        center: [-1.25, -512.5],
        bounds: Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(720.))),
        ..Default::default()
    };
    for scale in [0.0625, 1., 3.9, 4., 8., 16., 64., 256.] {
        camera.scale = scale;
        let tiles = camera.visible(0);
        let span = camera.level() * 256;
        assert!(tiles.iter().all(|k| k.x % span == 0 && k.z % span == 0));
        for corner in [
            camera.bounds.origin,
            camera.bounds.center(),
            camera.bounds.bottom_right() - point(px(1.), px(1.)),
        ] {
            assert!(
                tiles
                    .iter()
                    .any(|k| camera.tile_bounds(*k).contains(&corner))
            );
        }
    }
}

#[test]
fn continuous_drag_moves_before_release_and_does_not_select_a_pin() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, panel) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    let bounds = window.update(|_, cx| panel.read(cx).camera.bounds);
    assert!(bounds.size.width > px(0.) && bounds.size.height > px(0.));
    let start = bounds.center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    window.simulate_mouse_down(start, button, modifiers);
    for delta in [10., 24., 71., -22.] {
        window.simulate_mouse_move(start + point(px(delta), px(8.)), button, modifiers);
        let center = window.update(|_, cx| panel.read(cx).camera.center);
        assert_eq!(center, [-4. * f64::from(delta), -32.]);
    }
    let end = start + point(px(-22.), px(8.));
    window.simulate_mouse_up(end, button, modifiers);
    window.update(|_, cx| {
        let lab = panel.read(cx);
        assert!(lab.drag.is_none() && lab.pin.is_none());
        assert_eq!(lab.request(cx).unwrap().1, [88, -32]);
    });
    window.simulate_mouse_down(start, button, modifiers);
    window.simulate_mouse_up(start, button, modifiers);
    window.update(|_, cx| assert_eq!(panel.read(cx).pin, Some([88, -32])));
    app.quit();
    Ok(())
}

#[test]
fn adjacent_tiles_share_device_edges_under_fractional_zoom() {
    use axlauncher_core::desktop::seed_map::{Region, TILE_SIZE};
    for density in [1., 1.25, 1.5, 2.] {
        let camera = Camera {
            center: [-195.4, 58.81],
            scale: 3.576,
            density,
            bounds: Bounds::new(point(px(70.), px(110.)), size(px(1101.), px(768.))),
        };
        let key = Region {
            x: -TILE_SIZE * 4,
            z: 0,
            scale: 4,
            preview: false,
        };
        let a = camera.tile_bounds(key);
        let b = camera.tile_bounds(Region { x: 0, ..key });
        let c = camera.tile_bounds(Region {
            z: 4 * TILE_SIZE,
            ..key
        });
        let pixel = |v: Pixels| (f32::from(v) * density).round();
        assert_eq!(pixel(a.right()), pixel(b.left()));
        assert_eq!(pixel(a.bottom()), pixel(c.top()));
    }
}

#[test]
fn original_artwork_decodes_for_each_layer_and_end_city_variant() {
    use axlauncher_core::desktop::seed_map::Marker;
    let mut icons = icons::Icons::default();
    icons.load().unwrap();
    for kind in Feature::ALL {
        assert!(
            icons
                .get(Marker {
                    kind,
                    at: [0, 0],
                    ship: None
                })
                .is_some()
        );
    }
    let city = |ship| {
        icons
            .get(Marker {
                kind: Feature::EndCity,
                at: [0, 0],
                ship: Some(ship),
            })
            .unwrap()
    };
    assert_ne!(city(true).as_bytes(0), city(false).as_bytes(0));
}

#[test]
fn changing_language_keeps_large_biomes_and_depth_selectable() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, panel) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        set_interface_locale("en-US", cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    choose_next(&mut window, "map-edition", "Java Edition");
    choose_next(&mut window, "map-depth", "Surface (Y=128)");
    let english_world = app.read(|cx| {
        let lab = panel.read(cx);
        let world = lab.request(cx).unwrap().0;
        assert_ne!(world, world.with_large_biomes(false));
        assert_eq!(world.elevation, 16);
        world
    });

    window.update(|window, cx| {
        set_interface_locale("zh-CN", cx);
        panel.update(cx, |lab, cx| lab.refresh_language(window, cx));
    });
    picker_position(&mut window, "map-edition", "Java 版：大型生物群系");
    app.read(|cx| assert_eq!(panel.read(cx).request(cx).unwrap().0, english_world));
    choose_next(&mut window, "map-depth", "浅层地下 (Y=16)");
    picker_position(&mut window, "map-depth", "深层地下 (Y=-32)");
    app.read(|cx| {
        let world = panel.read(cx).request(cx).unwrap().0;
        assert_eq!(world.elevation, -32);
        assert_ne!(world, world.with_large_biomes(false));
    });
    app.update(|cx| set_interface_locale("en-US", cx));
    app.quit();
    Ok(())
}

fn picker_position(window: &mut VisualTestContext, id: &'static str, title: &str) -> Point<Pixels> {
    window.run_until_parked();
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let id = ElementId::from(id);
        let nodes = accessibility_snapshots(window);
        let picker = nodes
            .iter()
            .find(|node| node.path().last() == Some(&id) && node.value().is_some())
            .expect("visible seed map picker");
        assert_eq!(picker.value(), Some(title));
        picker.bounds().center()
    })
}

fn choose_next(window: &mut VisualTestContext, id: &'static str, title: &str) {
    let position = picker_position(window, id, title);
    window.simulate_click(position, Modifiers::default());
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.simulate_keystrokes("down enter");
}
