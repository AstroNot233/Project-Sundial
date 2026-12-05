// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::Cursor;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use axlauncher_content_render::{
    ContentDocument, ContentImages, ContentRenderer, ContentType, ImageFetchError,
};
use axlauncher_ui::{
    AppContext as _, Bounds, Context, IntoElement, Render, Window, WindowBounds, WindowExt as _,
    WindowOptions, div, kit, point, px, size,
};
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use url::Url;

static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
const SVG_BADGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48"><rect width="64" height="48" fill="#4c1"/></svg>"##;

#[test]
fn standalone_images_share_one_fetch_for_the_same_url() {
    let cx = TestAppContext::single();
    let fetches = Arc::new(AtomicUsize::new(0));
    let requests = fetches.clone();
    let renderer = ContentRenderer::new(move |url| {
        assert_eq!(url, "https://example.com/icon.svg");
        requests.fetch_add(1, Ordering::Relaxed);
        async { Ok(SVG_BADGE.to_vec()) }
    });
    let (handle, view) = cx.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            let images = renderer.images(cx);
            cx.new(|_| ImageList { images, loaded: 0 })
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &cx);
    window.run_until_parked();
    window.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|cx| assert_eq!(view.read(cx).loaded, 2));
    assert_eq!(fetches.load(Ordering::Relaxed), 1);
    cx.quit();
}

struct ImageList {
    images: ContentImages,
    loaded: usize,
}

impl Render for ImageList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let urls = [
            "https://example.com/icon.svg",
            "https://example.com/icon.svg#preview",
        ];
        self.loaded = urls
            .into_iter()
            .filter(|url| self.images.load(url, window, cx).is_some())
            .count();
        assert!(self.images.load("file:///icon.svg", window, cx).is_none());
        div()
    }
}

#[test]
fn retries_a_failed_relative_image_then_opens_the_preview() {
    let cx = TestAppContext::single();
    let (handle, view) = mount(
        &cx,
        retryable_image,
        ContentType::Html,
        r#"<p><img src="images/badge#preview" width="64" height="48" alt="Badge"></p>"#,
    );
    let mut window = VisualTestContext::from_window(handle, &cx);
    window.run_until_parked();
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 1);
    window.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    window.update(|window, cx| assert!(!window.has_active_dialog(cx)));

    cx.update(|cx| view.update(cx, |view, cx| view.0.retry_images(cx)));
    window.run_until_parked();
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
    window.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    window.update(|window, cx| assert!(window.has_active_dialog(cx)));
    cx.update(|cx| view.update(cx, |view, cx| view.0.retry_images(cx)));
    window.run_until_parked();
    assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
    cx.quit();
}

#[test]
fn linked_html_image_opens_the_resolved_destination() {
    let cx = TestAppContext::single();
    let (handle, _) = mount(
        &cx,
        |url| async move {
            assert_eq!(url, "https://example.com/projects/images/badge.png");
            Ok(png())
        },
        ContentType::Html,
        r#"<p><a href="/linkout?target=forge"><img src="images/badge.png" width="64" height="48" alt="Forge"></a></p>"#,
    );
    let mut window = VisualTestContext::from_window(handle, &cx);
    window.run_until_parked();
    window.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/linkout?target=forge")
    );
    cx.quit();
}

#[test]
fn opens_a_downloaded_svg_in_the_markdown_image_preview() {
    let cx = TestAppContext::single();
    let (handle, _) = mount(
        &cx,
        |_| async { Ok(SVG_BADGE.to_vec()) },
        ContentType::Markdown,
        "![Badge](images/badge.svg)",
    );
    let mut window = VisualTestContext::from_window(handle, &cx);
    window.run_until_parked();
    let trigger = window.update(|window, cx| {
        window.focus_next(cx);
        window.draw(cx).clear(cx);
        window
            .focused(cx)
            .expect("the preview button is a tab stop")
    });
    press_key(&mut window, "enter");
    window.update(|window, cx| {
        assert!(window.has_active_dialog(cx));
        assert!(!trigger.is_focused(window));
        window.draw(cx).clear(cx);
    });
    press_key(&mut window, "escape");
    window.update(|window, cx| {
        assert!(!window.has_active_dialog(cx));
        assert!(trigger.is_focused(window));
    });
    cx.quit();
}

#[test]
fn enter_opens_the_destination_of_a_focused_markdown_image_link() {
    for available in [true, false] {
        let cx = TestAppContext::single();
        let (handle, _) = mount(
            &cx,
            move |url| markdown_badge(url, available),
            ContentType::Markdown,
            "[![Badge](images/badge.png)](/target)",
        );
        let mut window = VisualTestContext::from_window(handle, &cx);
        window.run_until_parked();
        window.update(|window, cx| {
            window.focus_next(cx);
            assert!(
                window.focused(cx).is_some(),
                "the link should be a tab stop"
            );
            window.draw(cx).clear(cx);
        });
        assert_eq!(cx.opened_url(), None);
        press_key(&mut window, "enter");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.com/target")
        );
        cx.quit();
    }
}

async fn markdown_badge(url: String, available: bool) -> Result<Vec<u8>, ImageFetchError> {
    assert_eq!(url, "https://example.com/projects/images/badge.png");
    if available {
        Ok(png())
    } else {
        Err(ImageFetchError::permanent("offline"))
    }
}

fn press_key(window: &mut VisualTestContext, key: &str) {
    let keystroke =
        window.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    window.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    window.simulate_event(KeyUpEvent { keystroke });
}

struct Preview(ContentDocument);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        self.0.view().scrollable(true)
    }
}

fn mount<Request: Future<Output = Result<Vec<u8>, ImageFetchError>> + Send + 'static>(
    cx: &TestAppContext,
    fetch: impl Fn(String) -> Request + Send + Sync + 'static,
    content_type: ContentType,
    source: &str,
) -> (
    axlauncher_ui::AnyWindowHandle,
    axlauncher_ui::Entity<Preview>,
) {
    cx.update(|cx| {
        kit::init(cx);
        kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(600.), px(400.)),
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| {
                let base = Url::parse("https://example.com/projects/create").unwrap();
                let document =
                    ContentRenderer::new(fetch).document(content_type, source, Some(base), cx);
                cx.new(|_| Preview(document))
            },
        )
        .unwrap()
    })
}

async fn retryable_image(url: String) -> Result<Vec<u8>, ImageFetchError> {
    assert_eq!(url, "https://example.com/projects/images/badge");
    if ATTEMPTS.fetch_add(1, Ordering::SeqCst) == 0 {
        return Err(ImageFetchError::retryable("offline", Duration::ZERO));
    }
    Ok(SVG_BADGE.to_vec())
}

fn png() -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(64, 48)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}
