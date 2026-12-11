// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_ui::{Context, IntoElement, Render, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

struct Content;

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
    }
}

#[test]
fn completing_a_dismissed_upload_does_not_close_the_active_dialog() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Content))
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let deletion = Rc::new(Cell::new(Deletion::Pending));
        let request = Rc::downgrade(&deletion);
        drop(deletion);
        open_quiet_dialog(window, cx, |dialog, _, _| dialog.title("Another dialog"));
        finish_deletion(&request, Ok(()), window, cx);
        assert!(window.has_active_dialog(cx));
    });
    app.quit();
    Ok(())
}
