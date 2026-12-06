// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn grid_cards_use_the_ardot_metrics_and_footer_bands() {
    assert_eq!((CARD_WIDTH, CARD_RADIUS), (px(261.), px(14.)));
    assert_eq!((ART_SIZE, ART_RADIUS), (px(44.), px(12.)));
    assert_eq!(NEW_MIN_HEIGHT, px(178.));
    let dark = card_colors(Palette::Dark);
    assert_eq!(dark.footer, 0x00000024);
    assert!(dark.resting_shadow.is_none());
    let light = card_colors(Palette::Light);
    assert_eq!(light.footer, 0x00000006);
    assert_eq!(light.resting_shadow, Some(0x0000000A));
    assert_eq!(resting_drop(0x0000000A).blur_radius, px(2.));
    assert_eq!((COVER_HEIGHT, COVER_INSET), (px(172.), px(12.)));
    assert_eq!((FAVORITE_SIZE, FAVORITE_RADIUS), (px(30.), px(9.)));
    assert_eq!((dark.badge, dark.favorite), (0x14121E73, 0x14121E8C));
    assert_eq!((light.badge, light.favorite), (0xFFFFFF8C, 0xFFFFFFBF));
}
