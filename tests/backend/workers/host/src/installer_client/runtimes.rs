// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_lock_request_must_name_one_managed_runtime_component() {
    let root = Path::new("runtimes");
    assert!(one_child(root, &root.join("java-runtime-delta")));
    assert!(!one_child(root, root));
    assert!(!one_child(root, &root.join("component/bin")));
    assert!(!one_child(root, &root.join("../outside")));
    assert!(!one_child(root, Path::new("another-root/component")));
}
