// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::Page;
use axlauncher_ui::{
    AppContext, Context, ElementId, IntoElement, Palette, ParentElement, Pixels, Point, Render,
    Role, Styled, Window, WindowOptions, accessibility_snapshots, h_flex, kit, navigation_rail,
    navigation_tile, px,
};
use gpui::{
    Bounds, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
    WindowBounds, size,
};

struct SidebarFixture {
    active: Page,
}

impl SidebarFixture {
    fn tile(&self, page: Page, cx: &Context<'_, Self>) -> axlauncher_ui::AnyElement {
        navigation_tile(
            ElementId::named_usize("navigate", page as usize),
            page.icon(),
            page.label(cx),
            self.active == page,
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.active = page;
            cx.notify();
        }))
        .into_any_element()
    }
}

impl Render for SidebarFixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let primary = [
            Page::Home,
            Page::Instances,
            Page::Content,
            Page::Discover,
            Page::Downloads,
        ]
        .into_iter()
        .map(|page| self.tile(page, cx));
        let mut footer = vec![self.tile(Page::Settings, cx)];
        #[cfg(feature = "dev-tools")]
        footer.extend([
            self.tile(Page::Debug, cx),
            self.tile(Page::ComponentPreview, cx),
        ]);
        h_flex()
            .size_full()
            .child(navigation_rail("main-sidebar", primary, footer, cx))
    }
}

#[test]
fn sidebar_uses_navigation_rail_tiles_and_updates_active_page() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, fixture) = app.update(|cx| {
        Palette::Dark.install(cx);
        let bounds = WindowBounds::Windowed(Bounds::centered(None, size(px(800.), px(600.)), cx));
        kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| SidebarFixture { active: Page::Home }),
        )
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();

    let (instances_center, settings_center) = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_rail_geometry(window)
    });

    click_point(&mut window, instances_center);
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(fixture.read(cx).active, Page::Instances);
        assert_ne!(tile_checked(window, Page::Home), Some(true));
        assert_eq!(tile_checked(window, Page::Instances), Some(true));
    });

    click_point(&mut window, settings_center);
    window.update(|_, cx| assert_eq!(fixture.read(cx).active, Page::Settings));

    app.quit();
    Ok(())
}

fn assert_rail_geometry(window: &Window) -> (Point<Pixels>, Point<Pixels>) {
    let snapshots = accessibility_snapshots(window);
    let rail_id = ElementId::from("main-sidebar");
    let rail = snapshots
        .iter()
        .find(|s| s.path().last() == Some(&rail_id))
        .unwrap()
        .bounds();
    assert_eq!(rail.size.width, px(72.));

    let nav_buttons: Vec<_> = snapshots
        .iter()
        .filter(|s| s.role() == Some(Role::Button))
        .collect();
    assert!(nav_buttons.len() >= 6);
    for button in &nav_buttons {
        assert_eq!(button.bounds().size.width, px(56.));
        assert_eq!(button.bounds().size.height, px(56.));
    }

    let instances = tile_bounds(&snapshots, Page::Instances);
    let settings = tile_bounds(&snapshots, Page::Settings);
    assert!(settings.top() > instances.bottom());
    (instances.center(), settings.center())
}

fn tile_bounds(
    snapshots: &[kit::base::test_support::ElementSnapshot],
    page: Page,
) -> Bounds<Pixels> {
    let id = ElementId::named_usize("navigate", page as usize);
    snapshots
        .iter()
        .find(|s| s.path().last() == Some(&id))
        .unwrap()
        .bounds()
}

fn tile_checked(window: &Window, page: Page) -> Option<bool> {
    let id = ElementId::named_usize("navigate", page as usize);
    accessibility_snapshots(window)
        .into_iter()
        .find(|s| s.path().last() == Some(&id))
        .unwrap()
        .checked()
}

fn click_point(window: &mut VisualTestContext, position: Point<Pixels>) {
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
