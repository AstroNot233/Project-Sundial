use super::*;
use crate::instance_settings::InvalidEdit;

fn rejection() -> Reply {
    Reply::Rejected(InvalidEdit::InvalidHeap)
}

fn receive(frames: impl IntoIterator<Item = Event<Reply>>) -> Result<Reply, String> {
    let mut validated = None;
    frames
        .into_iter()
        .map(Some)
        .chain([None])
        .find_map(|frame| validation_result(&mut validated, frame))
        .unwrap()
}

#[test]
fn one_reply_requires_a_successful_terminal_frame() {
    let good = [Event::Reply(rejection()), Event::Finished(Ok(()))];
    assert_eq!(receive(good), Ok(rejection()));
    let failed = [
        Event::Reply(rejection()),
        Event::Finished(Err("exited".into())),
    ];
    assert_eq!(receive(failed), Err("exited".into()));
}

#[test]
fn a_duplicate_missing_or_truncated_reply_fails() {
    for frames in [
        vec![
            Event::Reply(rejection()),
            Event::Reply(rejection()),
            Event::Finished(Ok(())),
        ],
        vec![Event::Finished(Ok(()))],
        vec![Event::Reply(rejection())],
    ] {
        assert!(receive(frames).is_err());
    }
}
