// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn home_dock_and_version_block_use_the_ardot_metrics() {
    assert_eq!((DOCK_HEIGHT, DOCK_RADIUS), (px(84.), px(18.)));
    assert_eq!(
        (DOCK_START, DOCK_END, DOCK_STAT_GAP),
        (px(28.), px(16.), px(28.))
    );
    assert_eq!((DOCK_DARK, DOCK_LIGHT), (0x323549E6, 0xFFFFFFE6));
    assert_eq!((STAT_VALUE_TEXT, STAT_VALUE_LINE), (px(32.), px(34.)));
    assert_eq!((VERSION_TEXT, VERSION_LINE), (px(128.), px(118.)));
    assert_eq!((WELL_SIZE, WELL_RADIUS), (px(32.), px(9.)));
}
