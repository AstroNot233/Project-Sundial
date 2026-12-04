// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_ui::{WindowOptions, kit};
use gpui::TestAppContext;

#[test]
fn every_row_of_a_fifty_link_batch_is_reachable() {
    let total = 50usize;
    let pages = total.div_ceil(RESULTS_PER_PAGE);
    let visible: Vec<_> = (1..=pages)
        .flat_map(|page| result_page_range(total, page))
        .collect();
    assert_eq!(result_page_range(total, 1), 0..10);
    assert_eq!(result_page_range(total, pages), 40..50);
    assert!(visible.into_iter().eq(0..total));
}

#[test]
fn a_partial_final_page_has_no_empty_rows() {
    assert_eq!(result_page_range(53, 6), 50..53);
    assert_eq!(result_page_range(53, 99), 50..53);
    assert_eq!(result_page_range(0, 1), 0..0);
}

#[test]
fn pasted_links_keep_original_line_numbers_and_duplicate_urls() {
    let links =
        parse_links("  https://example.invalid/file \r\n\r\nhttps://example.invalid/file\n ");
    let lines: Vec<_> = links
        .iter()
        .map(|(line, url)| (*line, url.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            (1, "https://example.invalid/file"),
            (3, "https://example.invalid/file")
        ]
    );
}

#[test]
fn out_of_order_replies_keep_their_original_input_rows() {
    with_batch(|batch, cx| {
        batch.set_links(&parse_links("first\n\nthird"));
        let (report, outcomes) = mpsc::unbounded_channel();
        batch.outcomes = Some(outcomes);
        report.send((3, Err("bad URL".into()))).unwrap();
        report.send((1, Ok(()))).unwrap();
        batch.sample(cx);
        assert_eq!(batch.rows[0].result, Some(Ok(())));
        assert_eq!(batch.rows[1].result, Some(Err("bad URL".into())));
    });
}

#[test]
fn finishing_drains_reports_that_arrived_after_the_last_sample() {
    with_batch(|batch, cx| {
        batch.set_links(&parse_links("first"));
        let (report, outcomes) = mpsc::unbounded_channel();
        batch.outcomes = Some(outcomes);
        let error = "Could not complete batch";
        report.send((1, Ok(()))).unwrap();
        batch.finish_batch_probe(Err(error.into()), cx);
        assert_eq!(batch.rows[0].result, Some(Ok(())));
        assert!(batch.outcomes.is_none());
        assert_eq!(batch.summary().as_deref(), Some(error));
    });
}

#[test]
fn failed_rows_count_as_processed_but_not_saved() {
    with_batch(|batch, cx| {
        batch.set_links(&parse_links("first\nsecond\nthird"));
        batch.phase = Phase::Running;
        let (report, outcomes) = mpsc::unbounded_channel();
        batch.outcomes = Some(outcomes);
        report.send((2, Err("bad URL".into()))).unwrap();
        batch.sample(cx);
        assert_eq!(batch.counts.saved, 0);
        assert_eq!(batch.counts.failed, 1);
        assert!(batch.rows[0].result.is_none());
        assert!(batch.rows[2].result.is_none());
    });
}

#[test]
fn a_fresh_batch_resets_the_previous_results_and_page() {
    with_batch(|batch, cx| {
        batch.set_links(&parse_links("first"));
        let (report, outcomes) = mpsc::unbounded_channel();
        batch.outcomes = Some(outcomes);
        report.send((1, Ok(()))).unwrap();
        batch.sample(cx);
        batch.result_page = 2;
        batch.set_links(&parse_links("\nreplacement"));
        assert_eq!(batch.counts.saved, 0);
        assert_eq!(batch.result_page, 1);
        assert_eq!(batch.rows[0].line, 2);
        assert!(batch.rows[0].result.is_none());
    });
}

fn with_batch(test: impl FnOnce(&mut BatchDebug, &mut Context<'_, BatchDebug>)) {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let center = lifecycle.events().download_center();
    let app = TestAppContext::single();
    app.update(kit::init);
    let batch = app.update(|cx| open_batch(center, cx));
    app.update(|cx| batch.update(cx, test));
    app.quit();
}

fn open_batch(center: DownloadCenter, cx: &mut App) -> Entity<BatchDebug> {
    kit::open_window(WindowOptions::default(), cx, |window, cx| {
        cx.new(|cx| {
            BatchDebug::new(
                None,
                SettingsSnapshot::download_options(None),
                center,
                window,
                cx,
            )
        })
    })
    .unwrap()
    .1
}
