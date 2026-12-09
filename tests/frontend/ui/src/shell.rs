// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Bounds, WindowBounds, size};
#[cfg(feature = "test-support")]
use crate::{Modifiers, Pixels, Role, kit::VisualTestContext};

#[test]
fn shell_options_keep_the_window_name_and_hand_the_bar_to_the_app() {
    let bounds = Bounds::new(crate::Point::default(), size(px(1200.), px(800.)));
    let options = shell_window_options(
        "Axolotl",
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("axolotl".into()),
            ..Default::default()
        },
    );
    let titlebar = options.titlebar.expect("the shell configures a title bar");
    assert_eq!(
        titlebar.title.as_ref().map(|title| title.as_ref()),
        Some("Axolotl")
    );
    assert!(titlebar.appears_transparent);
    assert_eq!(
        titlebar.traffic_light_position,
        Some(point(TRAFFIC_LIGHT_X, TRAFFIC_LIGHT_Y))
    );
    assert!(options.app_owns_titlebar_drag);
    assert_eq!(options.app_id.as_deref(), Some("axolotl"));
    assert_eq!(options.window_bounds, Some(WindowBounds::Windowed(bounds)));
    let linux = cfg!(target_os = "linux");
    assert_eq!(
        options.window_decorations,
        linux.then_some(crate::WindowDecorations::Client)
    );
}

#[test]
fn caption_buttons_are_nearly_square_on_the_44px_bar() {
    assert_eq!(TITLE_BAR_HEIGHT, px(44.));
    assert!(CONTROL_WIDTH >= TITLE_BAR_HEIGHT && CONTROL_WIDTH - TITLE_BAR_HEIGHT <= px(4.));
    // The 14px traffic lights sit on the bar's center line.
    assert_eq!(TRAFFIC_LIGHT_Y * 2. + px(14.), TITLE_BAR_HEIGHT);
}

#[cfg(feature = "test-support")]
struct FullscreenFixture;

#[cfg(feature = "test-support")]
const CLOSE_WINDOW: &str = "Close Window";
#[cfg(feature = "test-support")]
const EXIT_FULL_SCREEN: &str = "Exit Full Screen";

#[cfg(feature = "test-support")]
impl crate::Render for FullscreenFixture {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut crate::Context<'_, Self>,
    ) -> impl IntoElement {
        shell_title_bar("Axolotl", CLOSE_WINDOW, EXIT_FULL_SCREEN, window, cx)
    }
}

#[cfg(feature = "test-support")]
#[test]
fn shell_title_bar_shows_functional_fullscreen_controls_only_on_macos() -> crate::kit::Result<()> {
    use crate::kit::{AppContext, TestAppContext};

    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        crate::Palette::Dark.install(cx);
        let options = shell_window_options("Axolotl", WindowOptions::default());
        crate::kit::open_window(options, cx, |_, cx| cx.new(|_| FullscreenFixture))
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    assert_eq!(fullscreen_button_bounds(&mut window), [None, None]);

    window.update(|window, _| window.toggle_fullscreen());
    let [close, exit] = fullscreen_button_bounds(&mut window);
    if cfg!(target_os = "macos") {
        let close = close.expect("the title bar offers Close Window");
        let exit = exit.expect("the title bar offers Exit Full Screen");
        assert!(close.left() >= TRAFFIC_LIGHT_INSET && exit.left() >= TRAFFIC_LIGHT_INSET);

        window.simulate_click(exit.center(), Modifiers::default());
        window.update(|window, _| assert!(!window.is_fullscreen()));
        assert_eq!(fullscreen_button_bounds(&mut window), [None, None]);

        window.update(|window, _| window.toggle_fullscreen());
        let [close, _] = fullscreen_button_bounds(&mut window);
        let close = close.expect("the title bar restores Close Window on reentry");
        window.simulate_click(close.center(), Modifiers::default());
        app.update(|cx| assert!(cx.windows().is_empty()));
    } else {
        assert_eq!([close, exit], [None, None]);
    }
    app.quit();
    Ok(())
}

#[cfg(feature = "test-support")]
fn fullscreen_button_bounds(window: &mut VisualTestContext) -> [Option<Bounds<Pixels>>; 2] {
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let buttons = crate::accessibility_snapshots(window);
        [CLOSE_WINDOW, EXIT_FULL_SCREEN].map(|label| {
            buttons
                .iter()
                .find(|button| button.role() == Some(Role::Button) && button.label() == Some(label))
                .map(crate::kit::base::test_support::ElementSnapshot::bounds)
        })
    })
}
