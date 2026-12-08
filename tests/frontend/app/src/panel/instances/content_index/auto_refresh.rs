// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#![cfg(debug_assertions)]

use axlauncher_core::desktop::content::ContentStage;
use axlauncher_core::desktop::events::{DesktopLifecycle, EventView};
use axlauncher_event::{EventEnvelope, EventOrigin};
use axlauncher_ui::{WindowOptions, kit};
use gpui::TestAppContext;

use super::*;

#[test]
fn opening_stale_content_refreshes_once_and_progress_leaves_the_rows_visible() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let app = TestAppContext::single();
    let (_, panel) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| populated(lifecycle.events(), window, cx))
        })
        .unwrap()
    });
    app.update(|cx| panel.update(cx, verify_stale_open));
    app.quit();
}

fn verify_stale_open(panel: &mut ContentIndexDebug, cx: &mut Context<'_, ContentIndexDebug>) {
    let generation = panel.revision.request(1, false).unwrap();
    let mut list = ContentList {
        entries: vec![fixture_row(1)],
        refresh: None,
        revision: 1,
        needs_refresh: false,
    };
    panel.auto_refresh_pending = true;
    panel.apply_list(generation, Ok(list.clone()), cx);
    assert!(panel.terminal_watch.is_none());

    list.needs_refresh = true;
    panel.auto_refresh_pending = true;
    panel.apply_list(generation, Ok(list.clone()), cx);
    let ticket = panel.terminal_watch.as_ref().unwrap().ticket;
    assert!(!panel.auto_refresh_pending);
    assert_eq!(panel.entries.as_ref(), &[fixture_row(1)]);

    let scope = panel.scope.unwrap();
    panel.active = Some(ticket);
    panel.list_task = None;
    let sample = ContentRefreshEvent {
        terminal: ticket.terminal,
        stage: ContentStage::Hashing,
        files: 0,
        hashed: 0,
        resolved: 0,
        revision: 2,
    };
    let event = EventView::from(EventEnvelope::new(scope, EventOrigin::System, sample));
    panel.sample(&event, cx);
    assert_eq!(panel.progress, Some(sample));
    assert_eq!(panel.entries.as_ref(), &[fixture_row(1)]);
    assert!(panel.list_task.is_none());
    let interim = ContentList {
        entries: vec![fixture_row(2)],
        refresh: Some(ticket),
        revision: 2,
        needs_refresh: true,
    };
    panel.apply_list(generation, Ok(interim), cx);
    assert_eq!(panel.entries.as_ref(), &[fixture_row(1)]);

    panel.apply_list(generation, Ok(list), cx);
    assert_eq!(panel.terminal_watch.as_ref().unwrap().ticket, ticket);
    panel.close();
    assert!(panel.scope.is_none());
    assert_eq!(panel.subscriptions.len(), 0);
    assert!(panel.terminal_watch.is_none());
}
