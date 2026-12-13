use axlauncher_ui::{
    ElementId, MouseButton, MouseDownEvent, MouseUpEvent, Palette, WindowOptions,
    accessibility_snapshots, kit, set_interface_locale,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

#[test]
fn lab_uses_the_shell_locale_and_returns_to_the_tool_picker() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, home) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        set_interface_locale("en-US", cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| LabHome::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        assert_eq!(tr(cx, Tool::SeedMap.title_key()), "Seed map");
        let (category, favorite_filter) = {
            let lab = home.read(cx);
            (lab.category.clone(), lab.favorite_filter.clone())
        };
        category.update(cx, |picker, cx| {
            picker.set_selected_value(&Some(Category::World), window, cx);
        });
        favorite_filter.update(cx, |picker, cx| {
            picker.set_selected_value(&FavoriteFilter::NotFavorite, window, cx);
        });
        set_interface_locale("zh-CN", cx);
        home.update(cx, |lab, cx| lab.refresh_language(window, cx));
        assert_eq!(tr(cx, Tool::SeedMap.title_key()), "种子地图");
        assert_eq!(
            category.read(cx).selected_value(),
            Some(&Some(Category::World))
        );
        assert_eq!(
            favorite_filter.read(cx).selected_value(),
            Some(&FavoriteFilter::NotFavorite)
        );
    });
    assert_picker_title(&mut window, "lab-category", "世界");
    assert_picker_title(&mut window, "lab-favorites", "未收藏");
    click(&mut window, ("lab-enter", Tool::SeedMap as usize));
    app.read(|cx| assert_eq!(home.read(cx).tool, Some(Tool::SeedMap)));
    click(&mut window, "lab-back");
    app.read(|cx| assert_eq!(home.read(cx).tool, None));
    app.update(|cx| set_interface_locale("en-US", cx));
    app.quit();
    Ok(())
}

fn click(window: &mut VisualTestContext, id: impl Into<ElementId>) {
    window.run_until_parked();
    let id = id.into();
    let position = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        accessibility_snapshots(window)
            .iter()
            .find(|snapshot| snapshot.path().last() == Some(&id))
            .expect("visible Lab button")
            .bounds()
            .center()
    });
    window.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    window.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
}

fn assert_picker_title(window: &mut VisualTestContext, id: &'static str, title: &str) {
    window.run_until_parked();
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let id = ElementId::from(id);
        assert!(
            accessibility_snapshots(window)
                .iter()
                .any(|node| { node.path().last() == Some(&id) && node.value() == Some(title) })
        );
    });
}
