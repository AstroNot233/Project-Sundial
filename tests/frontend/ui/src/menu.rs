// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{Palette, px, rgba, tokens};

#[test]
fn menu_elevation_matches_ardot_dark_and_light_specs() {
    let dark_shadows = Palette::Dark.colors().menu_elevation();
    assert_eq!(dark_shadows.len(), 3);
    assert!(dark_shadows[0].inset);
    assert_eq!(dark_shadows[0].color, rgba(0xFFFFFF0F).into());
    assert_eq!(dark_shadows[1].blur_radius, px(32.));
    assert_eq!(dark_shadows[2].blur_radius, px(6.));

    let light_shadows = Palette::Light.colors().menu_elevation();
    assert_eq!(light_shadows.len(), 2);
    assert!(!light_shadows[0].inset);
    assert_eq!(light_shadows[0].color, rgba(0x1E233229).into());
    assert_eq!(light_shadows[1].color, rgba(0x1E233214).into());
}

#[test]
fn menu_metrics_match_ardot_design_constants() {
    assert_eq!(tokens::POPUP_RADIUS, px(12.));
    assert_eq!(tokens::MENU_WIDTH, px(224.));
    assert_eq!(tokens::MENU_PADDING, px(6.));
    assert_eq!(tokens::MENU_ITEM_HEIGHT, px(34.));
    assert_eq!(tokens::MENU_ITEM_RADIUS, px(8.));
    assert_eq!(tokens::MENU_ITEM_INSET, px(10.));
    assert_eq!(tokens::MENU_SECTION_HEIGHT, px(26.));
}
