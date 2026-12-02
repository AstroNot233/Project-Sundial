// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Palette, SharedString, WindowOptions, kit};
use gpui::TestAppContext;

use super::*;

#[test]
fn creation_preserves_a_registered_choice_and_resets_a_removed_root() {
    let app = TestAppContext::single();
    let temp = tempfile::tempdir().unwrap();
    let first = MinecraftRoot::new(temp.path().join("first"));
    let second = MinecraftRoot::new(temp.path().join("second"));
    app.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            let mut target = Destination::new(window, cx);
            target.configure_choices(vec![first.clone(), second.clone()], window, cx);
            assert!(target.selected(cx).is_none());
            select(&target, &second, window, cx);
            target.configure_choices(vec![second.clone(), first.clone()], window, cx);
            assert_eq!(target.selected(cx), Some(second));
            target.configure_choices(vec![first], window, cx);
            assert!(target.selected(cx).is_none());
            target.picker
        })
        .unwrap();
    });
    app.run_until_parked();
    app.quit();
}

fn select(target: &Destination, root: &MinecraftRoot, window: &mut Window, cx: &mut App) {
    let selected = SharedString::from(root.id().to_string());
    target.picker.update(cx, |picker, cx| {
        picker.set_selected_value(&selected, window, cx)
    });
}
