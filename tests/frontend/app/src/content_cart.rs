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
    cart.toggle_identity(key.clone(), std::slice::from_ref(&project), entry());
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
    cart.toggle_identity(key.clone(), std::slice::from_ref(&project), entry());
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
    cart.toggle_identity(first.clone(), std::slice::from_ref(&old), entry());
    cart.toggle_identity(second.clone(), std::slice::from_ref(&old), entry());
    cart.toggle_identity(first.clone(), std::slice::from_ref(&extra), entry());
    cart.toggle_identity(packs.clone(), std::slice::from_ref(&old), entry());
    cart.settled(&first, std::slice::from_ref(&old));
    assert!(!cart.contains_any(&first, std::slice::from_ref(&old)));
    assert!(cart.contains_any(&first, std::slice::from_ref(&extra)));
    assert!(cart.contains_any(&second, std::slice::from_ref(&old)));
    assert!(cart.contains_any(&packs, std::slice::from_ref(&old)));
    cart.prune(&HashSet::from([first.0.clone()]));
    assert_eq!(
        cart.entries(&first)
            .map(|(project, _)| project)
            .collect::<Vec<_>>(),
        [&extra]
    );
    assert_eq!(cart.entries(&second).count(), 0);
}

fn entry() -> CartEntry {
    CartEntry::new("Example".to_owned(), None)
}

fn mod_key() -> CartKey {
    (
        InstanceKey::Minecraft {
            root: "18433825-23c7-41a4-bced-e1b95d5635cc".parse().unwrap(),
            folder: "first".into(),
        },
        ResourceKind::Mod,
    )
}

#[test]
fn unchecked_projects_stay_listed_but_leave_the_plan_roots() {
    let key = mod_key();
    let kept = ProjectRef::new(Platform::Modrinth, "kept");
    let skipped = ProjectRef::new(Platform::Modrinth, "skipped");
    let mut cart = ContentCart::default();
    cart.toggle_identity(key.clone(), std::slice::from_ref(&kept), entry());
    cart.toggle_identity(key.clone(), std::slice::from_ref(&skipped), entry());
    cart.set_checked(&key, &skipped, false);
    assert_eq!(cart.entries(&key).count(), 2);
    assert_eq!(cart.selected(&key).collect::<Vec<_>>(), [&kept]);

    cart.set_all_checked(&key, true);
    assert_eq!(cart.selected(&key).count(), 2);
    cart.set_checked(&key, &kept, false);
    cart.remove_checked(&key);
    assert_eq!(
        cart.entries(&key)
            .map(|(project, _)| project)
            .collect::<Vec<_>>(),
        [&kept]
    );
    cart.clear(&key);
    assert_eq!(cart.entries(&key).count(), 0);
}

#[test]
fn every_list_change_advances_the_revision_a_late_plan_must_match() {
    let key = mod_key();
    let project = ProjectRef::new(Platform::Modrinth, "example");
    let mut cart = ContentCart::default();
    cart.toggle_identity(key.clone(), std::slice::from_ref(&project), entry());
    let started = cart.revision(&key);
    cart.set_checked(&key, &project, false);
    assert!(cart.revision(&key) > started);
    assert!(cart.plan(&key).is_none());
}

#[test]
fn rows_show_checking_for_selected_projects_until_a_plan_arrives() {
    let key = mod_key();
    let checked = ProjectRef::new(Platform::Modrinth, "checked");
    let unchecked = ProjectRef::new(Platform::Modrinth, "unchecked");
    let mut cart = ContentCart::default();
    cart.toggle_identity(key.clone(), std::slice::from_ref(&checked), entry());
    cart.toggle_identity(key.clone(), std::slice::from_ref(&unchecked), entry());
    cart.set_checked(&key, &unchecked, false);
    let rows = rows::cart_rows(cart.entries(&key), None);
    let details: Vec<_> = rows
        .iter()
        .map(|row| (&row.project, row.role, row.detail.clone()))
        .collect();
    assert_eq!(
        details,
        [
            (
                &checked,
                rows::RowRole::Picked { checked: true },
                rows::RowDetail::Checking
            ),
            (
                &unchecked,
                rows::RowRole::Picked { checked: false },
                rows::RowDetail::Unselected
            ),
        ]
    );
}

#[test]
fn a_project_can_be_removed_from_the_cart_from_its_other_source() {
    let key = (
        InstanceKey::Minecraft {
            root: "18433825-23c7-41a4-bced-e1b95d5635cc".parse().unwrap(),
            folder: "first".into(),
        },
        ResourceKind::Mod,
    );
    let modern = ProjectRef::new(Platform::Modrinth, "sodium");
    let forge = ProjectRef::new(Platform::CurseForge, 42);
    let mut cart = ContentCart::default();
    cart.toggle_identity(key.clone(), &[modern.clone(), forge.clone()], entry());
    assert_eq!(cart.selected(&key).collect::<Vec<_>>(), [&modern]);
    assert!(cart.contains_any(&key, &[forge.clone(), modern.clone()]));
    cart.toggle_identity(key.clone(), &[forge, modern], entry());
    assert!(cart.entries(&key).next().is_none());
}
