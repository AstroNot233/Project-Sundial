// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Bounds, Focusable, WindowBounds, WindowOptions, kit, point, px, size};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use axlauncher_core::desktop::events::DesktopLifecycle;

#[test]
fn pressing_enter_on_an_empty_project_input_shows_validation() {
    let app = TestAppContext::single();
    let lifecycle = DesktopLifecycle::start().unwrap();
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
            |window, cx| test_discover(lifecycle.events(), window, cx),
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
        matches!(query_for(Provider::Modrinth, Mode::Match, sha1, None, None), Ok(Query::Match { value }) if value == sha1)
    );
    assert!(
        matches!(query_for(Provider::CurseForge, Mode::Match, fingerprint, None, None), Ok(Query::Match { value }) if value == fingerprint)
    );
    assert!(query_for(Provider::Modrinth, Mode::Match, fingerprint, None, None).is_err());
    assert!(query_for(Provider::CurseForge, Mode::Match, sha1, None, None).is_err());
}

#[test]
fn search_starts_on_the_first_page_with_the_selected_type_and_sort() {
    let selected_kind = Some(ProjectKind::ResourcePack);
    for provider in [Provider::Modrinth, Provider::CurseForge] {
        for selected in sort_options(provider).filter_map(|(sort, _)| sort) {
            assert!(matches!(
                query_for(provider, Mode::Search, "sodium", selected_kind, Some(selected)),
                Ok(Query::Search { term, kind, sort: Some(sort), cursor: None, .. })
                    if term == "sodium" && sort == selected && kind == selected_kind
            ));
        }
    }
    assert!(matches!(
        query_for(Provider::CurseForge, Mode::Project, "fresh-animations", selected_kind, None),
        Ok(Query::Project { key, kind }) if key == "fresh-animations" && kind == selected_kind
    ));
}

#[test]
fn bbsmc_supports_modpack_browsing_without_file_matching() {
    assert_eq!(
        ProjectKind::for_provider(Provider::BbsMc).collect::<Vec<_>>(),
        [ProjectKind::Modpack]
    );
    assert!(query_for(Provider::BbsMc, Mode::Match, "123", None, None).is_err());
}

#[test]
fn automatic_sort_uses_downloads_for_browsing_and_provider_relevance_for_keywords() {
    for (provider, keyword_sort) in [
        (Provider::Modrinth, SearchSort::Relevance),
        (Provider::CurseForge, SearchSort::Featured),
        (Provider::BbsMc, SearchSort::Relevance),
    ] {
        for (input, expected_term, expected_sort) in [
            ("", "", SearchSort::Downloads),
            ("  \t", "", SearchSort::Downloads),
            ("  Create  ", "Create", keyword_sort),
            ("机械动力", "机械动力", keyword_sort),
        ] {
            assert!(matches!(
                query_for(provider, Mode::Search, input, None, None),
                Ok(Query::Search { term, sort: Some(sort), .. })
                    if term == expected_term && sort == expected_sort
            ));
        }
    }
}

#[test]
fn provider_sort_labels_match_their_catalog_orderings() {
    let modes = |provider| sort_options(provider).collect::<Vec<_>>();
    let automatic = (None, "discover.sort.automatic");
    let downloads = (Some(SearchSort::Downloads), "discover.sort.downloads");
    assert_eq!(
        modes(Provider::Modrinth),
        [
            automatic,
            downloads,
            (Some(SearchSort::Relevance), "discover.sort.relevance")
        ]
    );
    assert_eq!(
        modes(Provider::CurseForge),
        [
            automatic,
            downloads,
            (Some(SearchSort::Featured), "discover.sort.featured")
        ]
    );
}

#[test]
fn content_type_picker_resets_a_curseforge_only_selection_on_modrinth() {
    let app = TestAppContext::single();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (handle, discover) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            test_discover(lifecycle.events(), window, cx)
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        assert_eq!(discover.read(cx).sort, None);
        discover.update(cx, |view, cx| view.select_mode(&0, window, cx));
        discover.update(cx, |view, cx| view.select_provider(&1, window, cx));
        let picker = discover.read(cx).kind_picker.clone();
        picker.update(cx, |picker, cx| {
            picker.set_selected_value(&Some(ProjectKind::World), window, cx);
        });
        assert_eq!(discover.read(cx).kind(cx), Some(ProjectKind::World));
        window.draw(cx).clear(cx);
        discover.update(cx, |view, _| view.sort = Some(SearchSort::Featured));
        discover.update(cx, |view, cx| view.select_provider(&0, window, cx));
        assert_eq!(picker.read(cx).selected_value(), Some(&None));
        assert_eq!(discover.read(cx).sort, None);
        window.draw(cx).clear(cx);
    });
    app.quit();
}

pub(super) fn test_discover(
    events: DesktopEvents,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) -> Entity<Discover> {
    cx.new(|cx| Discover::new(None, events, window, cx))
}
