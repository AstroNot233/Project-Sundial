// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn labeled_buttons_use_the_ardot_metrics_for_each_size() {
    for (size, text, line, icon, gap) in [
        (Size::XSmall, 12., 16., 12., 4.),
        (Size::Small, 13., 18., 14., 6.),
        (Size::Medium, 14., 20., 16., 6.),
        (Size::Large, 18., 24., 20., 10.),
    ] {
        let metrics = Metrics::for_size(size);
        assert_eq!(
            (metrics.text, metrics.line, metrics.icon, metrics.gap),
            (px(text), px(line), px(icon), px(gap))
        );
    }
}
