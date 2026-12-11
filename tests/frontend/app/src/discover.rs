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
        debug.update(cx, |view, cx| {
            view.set_scope(SearchScope::Only(Provider::Modrinth), window, cx);
            view.select_mode(&1, window, cx);
        });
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
fn match_input_is_validated_and_all_sources_detect_the_identifier() {
    let sha1 = "1291977c6adf83781e8580c6bb7315e0322d7064";
    let fingerprint = "4294967295";
    let query = |scope, input| {
        query_for(
            scope,
            Mode::Match,
            input,
            ProjectKind::Modpack,
            SearchOrder::Automatic,
        )
    };
    for scope in [SearchScope::All, SearchScope::Only(Provider::Modrinth)] {
        assert!(
            matches!(query(scope, sha1), Ok(Query::Match { provider: Provider::Modrinth, value }) if value == sha1)
        );
    }
    for scope in [SearchScope::All, SearchScope::Only(Provider::CurseForge)] {
        assert!(
            matches!(query(scope, fingerprint), Ok(Query::Match { provider: Provider::CurseForge, value }) if value == fingerprint)
        );
    }
    assert_eq!(
        query(SearchScope::All, "4294967296").err(),
        Some("discover.invalid-match")
    );
    assert!(query(SearchScope::Only(Provider::Modrinth), fingerprint).is_err());
    assert!(query(SearchScope::Only(Provider::CurseForge), sha1).is_err());
}

#[test]
fn search_starts_on_page_one_with_the_selected_kind_and_order() {
    for scope in [SearchScope::All, SearchScope::Only(Provider::CurseForge)] {
        for (order, _) in sort_options() {
            assert!(matches!(
                query_for(scope, Mode::Search, "  sodium  ", ProjectKind::ResourcePack, order),
                Ok(Query::Search { scope: selected, term, kind: ProjectKind::ResourcePack, order: selected_order, cursor: None, .. })
                    if term == "sodium" && selected == scope && selected_order == order
            ));
        }
    }
}

#[test]
fn project_lookup_requires_a_source() {
    let query = |scope| {
        query_for(
            scope,
            Mode::Project,
            "fresh-animations",
            ProjectKind::ResourcePack,
            SearchOrder::Automatic,
        )
    };
    assert_eq!(
        query(SearchScope::All).err(),
        Some("discover.project-source-required")
    );
    assert!(
        matches!(query(SearchScope::Only(Provider::CurseForge)), Ok(Query::Project {
        provider: Provider::CurseForge, key, kind: Some(ProjectKind::ResourcePack),
    }) if key == "fresh-animations")
    );
}

#[test]
fn bbsmc_supports_modpacks_without_file_matching() {
    let scope = SearchScope::Only(Provider::BbsMc);
    assert_eq!(
        ProjectKind::for_scope(scope).collect::<Vec<_>>(),
        [ProjectKind::Modpack]
    );
    assert!(
        query_for(
            scope,
            Mode::Match,
            "123",
            ProjectKind::Modpack,
            SearchOrder::Automatic
        )
        .is_err()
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
        let view = discover.read(cx);
        assert!(view.mode == Mode::Search);
        assert_eq!(view.scope, SearchScope::All);
        assert_eq!(view.kind(cx), ProjectKind::Modpack);
        assert_eq!(view.order, SearchOrder::Automatic);
        discover.update(cx, |view, cx| {
            view.set_scope(SearchScope::Only(Provider::CurseForge), window, cx)
        });
        let picker = discover.read(cx).kind_picker.clone();
        picker.update(cx, |picker, cx| {
            picker.set_selected_value(&ProjectKind::World, window, cx);
        });
        assert_eq!(discover.read(cx).kind(cx), ProjectKind::World);
        discover.update(cx, |view, cx| {
            view.set_scope(SearchScope::Only(Provider::Modrinth), window, cx)
        });
        assert_eq!(
            picker.read(cx).selected_value(),
            Some(&ProjectKind::Modpack)
        );
        window.draw(cx).clear(cx);
    });
    app.quit();
}

#[test]
fn direct_project_resubmission_uses_its_source_and_preserves_the_search_scope() {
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
        discover.update(cx, |view, cx| {
            assert_direct_project_source(view, SearchScope::All, window, cx)
        });
    });
    window.update(|window, cx| {
        let scope = SearchScope::Only(Provider::CurseForge);
        discover.update(cx, |view, cx| {
            assert_direct_project_source(view, scope, window, cx)
        });
    });
    app.quit();
}

fn assert_direct_project_source(
    view: &mut Discover,
    scope: SearchScope,
    window: &mut Window,
    cx: &mut Context<'_, Discover>,
) {
    view.set_scope(scope, window, cx);
    view.open_project(Provider::Modrinth, "prefilled".into(), window, cx);
    assert_eq!(view.lookup_scope(), SearchScope::Only(Provider::Modrinth));
    assert!(
        matches!(view.input_query(cx), Ok(Query::Project { provider: Provider::Modrinth, key, .. }) if key == "prefilled")
    );
    view.select_mode(&0, window, cx);
    assert_eq!(view.lookup_scope(), scope);
}

pub(super) fn test_discover(
    events: DesktopEvents,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) -> Entity<Discover> {
    cx.new(|cx| Discover::new(None, events, window, cx))
}
