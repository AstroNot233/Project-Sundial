// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn edge_ticks_span_the_view_or_center_in_bands() {
    assert_eq!(ticks(-100., 400., 5, false), vec![-100, 0, 100, 200, 300]);
    assert_eq!(ticks(0., 300., 3, true), vec![50, 150, 250]);
}
