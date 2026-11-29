// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Bounds, Focusable, WindowBounds, WindowOptions, kit, point, px, size};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

#[test]
fn pressing_enter_on_an_empty_project_input_shows_validation() {
    let app = TestAppContext::single();
    let (handle, debug) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(720.), px(560.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Discover::new(None, window, cx)),
        )
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let input = debug.read(cx).input.read(cx);
        input.focus_handle(cx).focus(window, cx);
        window.draw(cx).clear(cx);
    });
    window.simulate_keystrokes("enter");
    app.update(|cx| {
        let debug = debug.read(cx);
        assert_eq!(debug.error.as_deref(), Some("Enter a project ID or slug."));
        assert!(debug.request.is_none());
    });
    app.quit();
}

#[test]
fn match_input_is_validated_for_the_selected_provider() {
    let sha1 = "1291977c6adf83781e8580c6bb7315e0322d7064";
    let fingerprint = "4294967295";
    assert!(
        matches!(query_for(Provider::Modrinth, Mode::Match, sha1, None), Ok(Query::Match { value }) if value == sha1)
    );
    assert!(
        matches!(query_for(Provider::CurseForge, Mode::Match, fingerprint, None), Ok(Query::Match { value }) if value == fingerprint)
    );
    assert!(query_for(Provider::Modrinth, Mode::Match, fingerprint, None).is_err());
    assert!(query_for(Provider::CurseForge, Mode::Match, sha1, None).is_err());
}

#[test]
fn search_starts_on_the_first_page_with_the_selected_sort() {
    for provider in PROVIDERS {
        for (selected, _) in SORT_OPTIONS {
            assert!(matches!(
                query_for(provider, Mode::Search, "sodium", selected),
                Ok(Query::Search { term, sort, cursor: None })
                    if term == "sodium" && sort == selected
            ));
        }
    }
}
