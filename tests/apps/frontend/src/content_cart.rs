// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;

use axlauncher_core::desktop::content::Platform;
use axlauncher_core::desktop::instance_model::InstanceKey;

use super::*;

#[test]
fn pending_projects_stay_with_their_instance_and_only_completed_projects_leave() {
    let first = InstanceKey::Minecraft {
        root: "18433825-23c7-41a4-bced-e1b95d5635cc".parse().unwrap(),
        folder: "first".into(),
    };
    let second = InstanceKey::Minecraft {
        root: "18433825-23c7-41a4-bced-e1b95d5635cc".parse().unwrap(),
        folder: "second".into(),
    };
    let old = ProjectRef::new(Platform::Modrinth, "original");
    let extra = ProjectRef::new(Platform::Modrinth, "new");
    let mut cart = ContentCart::default();
    cart.toggle(&first, old.clone());
    cart.toggle(&second, old.clone());
    cart.toggle(&first, extra.clone());
    cart.settled(&first, std::slice::from_ref(&old));
    assert!(!cart.contains(&first, &old));
    assert!(cart.contains(&first, &extra));
    assert!(cart.contains(&second, &old));
    cart.prune(&HashSet::from([first.clone()]));
    assert_eq!(cart.projects(&first).collect::<Vec<_>>(), [&extra]);
    assert_eq!(cart.projects(&second).count(), 0);
}
