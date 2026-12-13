use std::rc::Rc;

use axlauncher_storage::DataDir;
use axlauncher_ui::{WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

#[test]
fn leaving_lab_cancels_area_work_and_keeps_partial_results() -> gpui::Result<()> {
    let directory = tempfile::tempdir()?;
    let root: DataRoot = DataDir::isolated(directory.path())?.into();
    let world = World::new("1", "1.21.3", Dimension::Overworld, 64).unwrap();
    let rect = [[0, 0], [31, 31]];
    let app = TestAppContext::single();
    let (handle, lab) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    let running = Rc::new(());
    let analysis = window.update(|window, cx| {
        lab.update(cx, |lab, cx| {
            lab.root = Some(root);
            lab.world = Some(world);
            lab.area.selected = Some(rect);
            lab.open_analysis(rect, window, cx);
            lab.area.panel.clone().unwrap()
        })
    });

    app.update(|cx| {
        analysis.update(cx, |panel, cx| {
            start_pending_run(panel, cx, Rc::clone(&running))
        })
    });
    app.run_until_parked();
    assert_eq!(Rc::strong_count(&running), 2);

    app.update(|cx| lab.update(cx, Lab::close));
    app.run_until_parked();
    app.read(|cx| {
        let panel = analysis.read(cx);
        assert_eq!(panel.status, Status::Canceled);
        assert_eq!(panel.progress.done, 1.);
        assert_eq!(lab.read(cx).area.selected, Some(rect));
    });
    assert_eq!(Rc::strong_count(&running), 1);
    app.quit();
    Ok(())
}

fn start_pending_run(panel: &mut AreaPanel, cx: &mut Context<'_, AreaPanel>, running: Rc<()>) {
    panel.begin(4, false);
    panel.progress.done = 1.;
    panel.track(cx.spawn(async move |_, _| {
        std::future::pending::<()>().await;
        drop(running);
    }));
}
