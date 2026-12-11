// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    Context, IntoElement, Render, Role, WindowOptions, accessibility_snapshots, kit,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

struct Findings;

impl Render for Findings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let primary = finding_section(
            "out-of-memory",
            "crash.rule.out-of-memory.title",
            "crash.rule.out-of-memory.body",
            &["raise-memory".into(), "review-memory".into()],
            ["First memory evidence", "Second memory evidence"]
                .map(str::to_owned)
                .into_iter(),
            true,
            cx,
        );
        let secondary = finding_section(
            "java-version",
            "crash.rule.java-version.title",
            "crash.rule.java-version.body",
            &["change-java".into()],
            ["Java version evidence".to_owned()].into_iter(),
            false,
            cx,
        );
        v_flex().child(primary).child(secondary)
    }
}

#[test]
fn repeated_crash_findings_keep_each_accessible_label() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Findings))
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let nodes = accessibility_snapshots(window);
        let labels = nodes.iter().filter(|node| node.role() == Some(Role::Label));
        assert_eq!(labels.clone().count(), 10);
        for evidence in [
            "First memory evidence",
            "Second memory evidence",
            "Java version evidence",
        ] {
            assert!(
                labels.clone().any(|node| node.value() == Some(evidence)),
                "missing {evidence}"
            );
        }
    });
    app.quit();
    Ok(())
}
