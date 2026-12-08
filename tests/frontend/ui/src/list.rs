// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{px, rgba};

#[test]
fn rows_alternate_tiers_and_selection_overrides_the_tier() {
    for palette in [Palette::Dark, Palette::Light] {
        let colors = palette.list_colors();
        assert_eq!(row_fill(colors, 0, false), colors.odd);
        assert_eq!(row_fill(colors, 1, false), colors.even);
        assert_eq!(row_fill(colors, 2, false), colors.odd);
        assert_eq!(row_fill(colors, 1, true), colors.selected);
        assert_ne!(colors.odd, colors.even);
    }
}

#[test]
fn row_tiers_and_selection_match_the_ardot_list_rows() {
    let dark = Palette::Dark.list_colors();
    assert_eq!(
        (dark.odd, dark.even, dark.selected),
        (0x2A2C3C, 0x252635, 0x373B55)
    );
    let light = Palette::Light.list_colors();
    assert_eq!(
        (light.odd, light.even, light.selected),
        (0xEFF1F4, 0xE8EBEF, 0xFFFFFF)
    );

    let dark_lift = dark.selected_elevation();
    assert_eq!(dark_lift.len(), 1);
    assert!(dark_lift[0].inset);
    assert_eq!(dark_lift[0].color, rgba(0xFFFFFF17).into());

    let light_lift = light.selected_elevation();
    assert_eq!(light_lift.len(), 2);
    assert!(!light_lift[0].inset);
    assert_eq!(light_lift[0].blur_radius, px(3.));
    assert!(light_lift[1].inset);
}

#[test]
fn row_kinds_use_the_design_densities_and_columns() {
    assert_eq!(list::INSTANCE_HEIGHT, px(72.));
    assert_eq!(list::CONTENT_HEIGHT, px(60.));
    assert_eq!(list::RESOURCE_MIN_HEIGHT, px(106.));
    assert_eq!(list::GROUP_HEIGHT, px(48.));
    assert_eq!(art_size(ListRowKind::Instance), px(44.));
    assert_eq!(art_size(ListRowKind::Content), px(40.));
    assert_eq!(art_size(ListRowKind::Resource), px(52.));
    assert_eq!(list::VERSION_COLUMN, px(250.));
    assert_eq!(list::CONTENT_ACTIONS, px(180.));
    assert_eq!(
        list::LOADER_COLUMN + list::GAME_VERSION_COLUMN + list::INSTANCE_ACTIONS,
        px(508.)
    );
}
