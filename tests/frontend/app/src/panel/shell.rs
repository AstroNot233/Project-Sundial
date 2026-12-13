// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use super::Page;
use axlauncher_ui::{
    AppContext, Button, Context, ElementId, IntoElement, Palette, ParentElement, Pixels, Point,
    Render, Role, Styled, Window, WindowOptions, accessibility_snapshots, div, h_flex, kit,
    navigation_rail, navigation_tile, px, v_flex,
};
use gpui::{
    Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TestAppContext,
    VisualTestContext, WindowBounds, size,
};

struct SidebarFixture {
    active: Page,
}

impl SidebarFixture {
    fn tile(&self, page: Page, cx: &Context<'_, Self>) -> axlauncher_ui::AnyElement {
        navigation_tile(
            ElementId::Name(page.navigation_id().into()),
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
        let primary = super::primary_tiles(
            |page| self.tile(page, cx),
            super::instance_content::idle_content_tile(cx).into_any_element(),
        );
        let footer = [
            Page::Settings,
            #[cfg(feature = "dev-tools")]
            Page::Debug,
            #[cfg(feature = "dev-tools")]
            Page::ComponentPreview,
        ]
        .map(|page| self.tile(page, cx));
        h_flex()
            .size_full()
            .child(navigation_rail("main-sidebar", primary, footer))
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

    let lab = window
        .update(|window, _| tile_bounds(&accessibility_snapshots(window), Page::Lab).center());
    click_point(&mut window, lab);
    window.update(|_, cx| assert_eq!(fixture.read(cx).active, Page::Lab));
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
    let id = ElementId::Name(page.navigation_id().into());
    snapshots
        .iter()
        .find(|s| s.path().last() == Some(&id))
        .unwrap()
        .bounds()
}

fn tile_checked(window: &Window, page: Page) -> Option<bool> {
    let id = ElementId::Name(page.navigation_id().into());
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

struct TooltipButtonFixture {
    hover_tooltip: bool,
    tooltip: &'static str,
    button_id: &'static str,
}

impl Render for TooltipButtonFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex().size_full().items_center().justify_center().child(
            div().child(
                Button::new(self.button_id)
                    .size(px(56.))
                    .label("Go")
                    .tooltip(self.tooltip)
                    .hover_tooltip(self.hover_tooltip)
                    .tooltip_show_delay(Duration::ZERO),
            ),
        )
    }
}

#[test]
fn long_hover_tooltip_stays_centered_over_button() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let mut window = open_tooltip_fixture(
        &app,
        TooltipButtonFixture {
            hover_tooltip: true,
            tooltip: "这是一段很长的悬浮提示文字，用于验证按钮上方居中显示并且多行文本也能保持居中对齐",
            button_id: "centered-tip-btn",
        },
    )?;

    let button_bounds = element_bounds(&mut window, "centered-tip-btn");
    hover_point(&mut window, button_bounds.center());
    let bubble_bounds = element_bounds(&mut window, "quiet-tooltip-bubble");

    assert!(
        bubble_bounds.size.width > button_bounds.size.width,
        "tooltip width {} should exceed trigger width {}",
        bubble_bounds.size.width,
        button_bounds.size.width,
    );
    assert!(
        bubble_bounds.size.width <= px(281.),
        "tooltip width {} should respect 280px cap",
        bubble_bounds.size.width,
    );
    let delta_x = (bubble_bounds.center().x - button_bounds.center().x).abs();
    assert!(
        delta_x <= px(1.),
        "expected tooltip center {} within 1px of button center {}",
        bubble_bounds.center().x,
        button_bounds.center().x,
    );
    app.quit();
    Ok(())
}

#[test]
fn hover_tooltip_can_be_toggled_off_on_single_button() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let mut window = open_tooltip_fixture(
        &app,
        TooltipButtonFixture {
            hover_tooltip: false,
            tooltip: "Should stay hidden when disabled per button",
            button_id: "silent-tip-btn",
        },
    )?;

    let button_bounds = element_bounds(&mut window, "silent-tip-btn");
    hover_point(&mut window, button_bounds.center());

    assert!(
        find_element_bounds(&mut window, "quiet-tooltip-bubble").is_none(),
        "button with hover_tooltip(false) should not show a hover tooltip",
    );
    app.quit();
    Ok(())
}

fn open_tooltip_fixture(
    app: &TestAppContext,
    fixture: TooltipButtonFixture,
) -> gpui::Result<VisualTestContext> {
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        let bounds = WindowBounds::Windowed(Bounds::centered(None, size(px(800.), px(400.)), cx));
        kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| fixture),
        )
    })?;
    let window = VisualTestContext::from_window(handle, app);
    window.run_until_parked();
    Ok(window)
}

fn hover_point(window: &mut VisualTestContext, position: Point<Pixels>) {
    window.simulate_event(MouseMoveEvent {
        position,
        ..Default::default()
    });
    window.run_until_parked();
}

fn element_bounds(window: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    find_element_bounds(window, name)
        .unwrap_or_else(|| panic!("expected snapshot for element `{name}`"))
}

fn find_element_bounds(
    window: &mut VisualTestContext,
    name: &'static str,
) -> Option<Bounds<Pixels>> {
    let id = ElementId::Name(name.into());
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        accessibility_snapshots(window)
            .into_iter()
            .find(|snapshot| snapshot.path().last() == Some(&id))
            .map(|snapshot| snapshot.bounds())
    })
}
