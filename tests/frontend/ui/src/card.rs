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
}
