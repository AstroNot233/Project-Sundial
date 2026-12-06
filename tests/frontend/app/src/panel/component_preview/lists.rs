// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    AppContext, Context, InteractiveElement, IntoElement, ListColumn, ListRowKind, Palette,
    ParentElement, Render, Styled, Window, WindowOptions, kit, list_actions, list_art, list_cell,
    list_header, list_header_cell, list_meta, list_primary, list_row, list_title, list_version, px,
    v_flex,
};
use gpui::{TestAppContext, VisualTestContext, size};

struct ContentList;

impl Render for ContentList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let kind = ListRowKind::Content;
        let header = list_header(kind, cx)
            .child(list_cell(kind, ListColumn::Select))
            .child(list_cell(kind, ListColumn::Art))
            .child(list_header_cell(
                kind,
                ListColumn::Primary,
                "Name",
                None,
                cx,
            ))
            .child(
                list_header_cell(kind, ListColumn::Version, "Version", None, cx)
                    .debug_selector(|| "header-version".into()),
            )
            .child(
                list_header_cell(kind, ListColumn::Actions, "Actions", None, cx)
                    .debug_selector(|| "header-actions".into()),
            );
        let row = list_row("row", kind, 0, true, cx)
            .debug_selector(|| "row".into())
            .child(list_cell(kind, ListColumn::Select))
            .child(list_art(kind, cx))
            .child(
                list_primary(kind, list_title(kind, "Sodium", false, cx)).child(list_meta(
                    None,
                    "CaffeineMC",
                    cx,
                )),
            )
            .child(
                list_version("0.6.13", "sodium-fabric-0.6.13+mc1.21.6.jar", false, cx)
                    .debug_selector(|| "row-version".into()),
            )
            .child(list_actions(kind).debug_selector(|| "row-actions".into()));
        v_flex().size_full().child(header).child(row)
    }
}

#[test]
fn content_header_columns_line_up_with_the_row_at_wide_and_narrow_widths() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| ContentList)
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    for width in [1128., 640.] {
        window.simulate_resize(size(px(width), px(400.)));
        window.update(|window, cx| window.draw(cx).clear(cx));
        let row = bounds(&mut window, "row");
        assert_eq!(row.size.height, px(60.));
        assert_eq!(row.size.width, px(width));
        let header_version = bounds(&mut window, "header-version");
        let row_version = bounds(&mut window, "row-version");
        assert_eq!(header_version.left(), row_version.left(), "at {width}px");
        assert_eq!(header_version.size.width, row_version.size.width);
        let header_actions = bounds(&mut window, "header-actions");
        let row_actions = bounds(&mut window, "row-actions");
        assert_eq!(header_actions.left(), row_actions.left());
        assert_eq!(row_actions.size.width, px(180.));
        assert!(row_actions.right() <= row.right());
    }
    app.quit();
    Ok(())
}

fn bounds(window: &mut VisualTestContext, name: &'static str) -> gpui::Bounds<gpui::Pixels> {
    window
        .debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} was not drawn"))
}
