// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content::RefreshOutcome;
use axlauncher_core::desktop::{bootstrap::content_client, events::DesktopLifecycle};
use axlauncher_event::{EventEnvelope, EventOrigin};
use axlauncher_ui::{WindowOptions, kit};
use gpui::TestAppContext;

use super::*;

#[test]
fn rebinding_a_refresh_terminal_before_the_old_task_runs_is_safe() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let client = content_client(&events);
    let app = TestAppContext::single();
    let (_, panel) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| ContentIndexDebug::new(events, client, window, cx))
        })
        .unwrap()
    });
    let terminal = ContentRefreshTerminal {
        subject: EventScope::System,
        kind: axlauncher_core::desktop::content::RefreshKind::Instance,
        outcome: RefreshOutcome::Canceled,
        revision: 0,
    };
    let ticket = RefreshTicket {
        terminal: EventEnvelope::new(EventScope::System, EventOrigin::System, terminal)
            .metadata()
            .id,
    };
    app.update(|cx| {
        panel.update(cx, |view, cx| {
            view.watch(ticket, cx);
            view.bind(None, false, cx);
            // The executor cannot poll the cancelled task between these calls.
            view.watch(ticket, cx);
        });
    });
    app.quit();
}
