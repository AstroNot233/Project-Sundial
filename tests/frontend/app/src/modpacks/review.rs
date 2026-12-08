// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_ui::{Palette, WindowOptions, accessibility_snapshots, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

struct Controls(ReviewDecision);

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let tab = resolution_tabs(true, "options.txt", &self.0, "fixture", cx);
        let backup = backup_control(self.0.keeps_backup(), |_, _, _| (), window, cx);
        v_flex().child(tab).child(backup)
    }
}

#[test]
fn the_review_selects_keep_mine_and_keeps_the_backup_by_default() {
    let app = TestAppContext::single();
    let handle = app.update(|cx| {
        Palette::Dark.install(cx);
        crate::i18n::set_language(LauncherLanguage::English, cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| Controls(ReviewDecision::default()))
        })
        .unwrap()
        .0
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|window, cx| {
        let entries = accessibility_snapshots(window);
        let node = |label| {
            entries
                .iter()
                .find(|entry| entry.label() == Some(label))
                .unwrap()
        };
        assert_eq!(
            node(tr(cx, "modpack-upgrade.keep-mine")).selected(),
            Some(true)
        );
        assert_ne!(
            node(tr(cx, "modpack-upgrade.use-pack")).selected(),
            Some(true)
        );
        assert_eq!(
            node(tr(cx, "modpack-upgrade.keep-backup")).checked(),
            Some(true)
        );
    });
    app.quit();
}

#[test]
fn the_review_omits_empty_groups() {
    assert!(review_groups(&[]).next().is_none());
}
