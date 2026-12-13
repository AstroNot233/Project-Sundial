use axlauncher_core::desktop::seed_map::Feature;
use axlauncher_storage::DataDir;
use axlauncher_ui::{WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

#[test]
fn history_reopens_in_order_and_edits_the_displayed_seed() -> gpui::Result<()> {
    let dir = tempfile::tempdir()?;
    let root: DataRoot = DataDir::isolated(dir.path())?.into();
    let app = TestAppContext::single();
    let (handle, lab) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Lab::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    let marker = Marker {
        kind: Feature::Village,
        at: [5, 10],
        ship: None,
    };
    window.update(|window, cx| {
        lab.update(cx, |lab, cx| {
            apply_edits(lab, root.clone(), marker, window, cx)
        });
    });
    app.run_until_parked();
    let saved = history::load(&root).unwrap();
    assert_eq!(saved.entries.len(), 1);
    let entry = saved.entries.first().unwrap();
    assert_eq!(entry.seed, "10292992");
    assert_eq!(entry.completed, vec![completed_key(marker)]);
    assert_eq!(
        entry
            .markers
            .iter()
            .map(|marker| marker.x)
            .collect::<Vec<_>>(),
        vec![3]
    );
    app.quit();
    Ok(())
}

fn apply_edits(
    lab: &mut Lab,
    root: DataRoot,
    marker: Marker,
    window: &mut Window,
    cx: &mut Context<'_, Lab>,
) {
    lab.root = Some(root);
    lab.record_generated_seed(true, cx);
    lab.clear_history(cx);
    lab.seed
        .update(cx, |input, cx| input.set_value("123", window, cx));
    for x in [1, 2, 3] {
        lab.add_marker([x, 0], window, cx);
    }
    lab.remove_marker(0, cx);
    lab.remove_marker(0, cx);
    lab.toggle_completed(marker, cx);
    lab.load_history(cx);
}
