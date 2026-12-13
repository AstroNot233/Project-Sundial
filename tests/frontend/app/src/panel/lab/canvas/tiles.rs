// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::panel::lab::Lab;
use axlauncher_core::desktop::seed_map::Feature;
use axlauncher_ui::AppContext;
use axlauncher_ui::{WindowOptions, kit, point, px};
use gpui::{TestAppContext, VisualTestContext};

#[test]
fn atlas_gutter_replicates_edges_without_shifting_the_image() {
    let pixels = RgbaImage::from_fn(3, 3, |x, y| Rgba([x as u8, y as u8, 0, 255]));
    let padded = pad_edges(&pixels);
    assert_eq!(padded.dimensions(), (5, 5));
    for x in 0..5 {
        for y in 0..5 {
            assert_eq!(
                padded.get_pixel(x, y),
                pixels.get_pixel(x.clamp(1, 3) - 1, y.clamp(1, 3) - 1)
            );
        }
    }
}

#[test]
fn toggling_layers_keeps_the_raster_and_marker_hits_follow_the_camera() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, panel) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    let key = Region {
        x: 0,
        z: 0,
        scale: 4,
        preview: false,
    };
    let village = Marker {
        kind: Feature::Village,
        at: [40, 40],
        ship: None,
    };
    let second = Marker {
        kind: Feature::Outpost,
        at: [140, 240],
        ship: None,
    };
    window.update(|_, cx| {
        panel.update(cx, |lab, cx| {
            lab.icons.load().unwrap();
            lab.layers.toggle(village.kind);
            lab.layers.toggle(second.kind);
            lab.camera.density = 1.;
            let tile = Tile {
                pixels: vec![100; 256 * 256 * 4],
                markers: vec![village, second],
            };
            lab.tiles.insert(key, Raster::new(key, tile), cx);
            assert_eq!(lab.marker_at(lab.camera.screen(village.at)), Some(village));
            lab.camera.move_to([24., 45.]);
            assert_eq!(lab.marker_at(lab.camera.screen(second.at)), Some(second));
            assert_eq!(lab.marker_at(point(px(-10.), px(-10.))), None);
            let image = lab.tiles.cache[&key].image.clone();
            lab.tiles.reset_markers();
            lab.tiles.update_markers(key, vec![second], cx);
            assert!(Arc::ptr_eq(&image, &lab.tiles.cache[&key].image));
            assert_eq!(lab.marker_at(lab.camera.screen(village.at)), None);
            cx.notify();
        })
    });
    window.run_until_parked();
    window.update(|window, cx| window.draw(cx).clear(cx));
    app.quit();
    Ok(())
}
