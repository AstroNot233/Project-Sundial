// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn install_list_uses_the_ardot_panel_and_row_metrics() {
    assert_eq!(PANEL_WIDTH, px(300.));
    assert_eq!((SELECTOR_HEIGHT, SELECTOR_RADIUS), (px(60.), px(12.)));
    assert_eq!((HEADER_HEIGHT, ROW_HEIGHT), (px(44.), px(52.)));
    assert_eq!((ROW_START, ROW_END, ROW_GAP), (px(16.), px(14.), px(10.)));
    assert_eq!((ROW_ART, ROW_ART_RADIUS), (px(32.), px(8.)));
    assert_eq!(
        (REMOVE_SIZE, REMOVE_RADIUS, REMOVE_ICON),
        (px(24.), px(7.), px(14.))
    );
    assert!(hairline(0xFFFFFF0F, px(1.), px(0.)).inset);
}
