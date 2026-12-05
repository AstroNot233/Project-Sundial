// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;

use axlauncher_core::desktop::content::Platform;
use axlauncher_core::desktop::instance_model::InstanceKey;

use super::*;

#[test]
fn opening_review_reuses_the_work_started_when_the_cart_changes() {
    use std::{cell::Cell, rc::Rc};

    let app = gpui::TestAppContext::single();
    let key = (
        InstanceKey::Minecraft {
            root: "18433825-23c7-41a4-bced-e1b95d5635cc".parse().unwrap(),
            folder: "first".into(),
        },
        ResourceKind::DataPack,
    );
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let mut cart = ContentCart::default();
    cart.toggle(key.clone(), project.clone());
    let calls = Rc::new(Cell::new(0));
    let request_calls = calls.clone();
    let reply = Analysis::worlds(async move {
        request_calls.set(request_calls.get() + 1);
        Ok(vec!["World".to_owned()])
    });
    app.update(|cx| cart.prefetch(&key, reply, cx));
    app.run_until_parked();
    assert_eq!(calls.get(), 1);

    let Some(Analysis::Worlds(review)) = cart.analysis(&key).cloned() else {
        panic!("missing prefetched worlds")
    };
    assert_eq!(review.peek().unwrap().as_ref().unwrap(), &["World"]);
    cart.toggle(key.clone(), project);
    assert!(cart.analysis(&key).is_none());
    app.quit();
}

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
    let first = (first, ResourceKind::Mod);
    let second = (second, ResourceKind::Mod);
    let packs = (first.0.clone(), ResourceKind::ResourcePack);
    cart.toggle(first.clone(), old.clone());
    cart.toggle(second.clone(), old.clone());
    cart.toggle(first.clone(), extra.clone());
    cart.toggle(packs.clone(), old.clone());
    cart.settled(&first, std::slice::from_ref(&old));
    assert!(!cart.contains(&first, &old));
    assert!(cart.contains(&first, &extra));
    assert!(cart.contains(&second, &old));
    assert!(cart.contains(&packs, &old));
    cart.prune(&HashSet::from([first.0.clone()]));
    assert_eq!(cart.projects(&first).collect::<Vec<_>>(), [&extra]);
    assert_eq!(cart.projects(&second).count(), 0);
}
