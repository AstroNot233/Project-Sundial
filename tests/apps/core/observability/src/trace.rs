// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::TraceContext;

#[test]
fn child_keeps_the_trace_and_points_at_its_parent() {
    let root = TraceContext::root();
    let child = root.child();
    let grandchild = child.child();

    assert_ne!(root.span_id, 0);
    assert_eq!(child.trace_id, root.trace_id);
    assert_eq!(child.parent_span_id, Some(root.span_id));
    assert_eq!(grandchild.trace_id, root.trace_id);
    assert_eq!(grandchild.parent_span_id, Some(child.span_id));
    assert_ne!(root.span_id, child.span_id);
}
