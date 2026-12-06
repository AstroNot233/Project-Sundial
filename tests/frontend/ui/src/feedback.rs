// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn indeterminate_span_slides_at_full_width_and_retracts_only_at_right_edge() {
    let mut reached_right_edge = false;
    for step in 0..=1000 {
        let delta = step as f32 / 1000.;
        let (start, end_inset) = indeterminate_span(delta);
        assert!((0.0..=1.0).contains(&start));
        assert!((0.0..=1.0).contains(&end_inset));
        assert!(start + end_inset <= 1.0 + 1e-6);

        if end_inset == 0.0 {
            reached_right_edge = true;
        } else {
            assert!(
                !reached_right_edge,
                "end_inset became non-zero ({end_inset}) at delta={delta} after reaching edge"
            );
        }

        if start > 0.0 && end_inset > 0.0 {
            let visible_width = 1.0 - start - end_inset;
            assert!(
                visible_width >= INDETERMINATE_WIDTH - 1e-4,
                "bar shrank to {visible_width} inside track at delta={delta}"
            );
        }
    }
    assert!(reached_right_edge);
}

#[test]
fn indeterminate_span_clamps_boundaries_and_non_finite_deltas() {
    assert_eq!(indeterminate_span(0.0), (0.0, 1.0));
    assert_eq!(indeterminate_span(1.0), (1.0, 0.0));
    assert_eq!(indeterminate_span(-0.5), indeterminate_span(0.0));
    assert_eq!(indeterminate_span(1.5), indeterminate_span(1.0));
    assert_eq!(indeterminate_span(f32::NAN), indeterminate_span(0.0));
    assert_eq!(indeterminate_span(f32::INFINITY), indeterminate_span(0.0));
}
