use std::io::Cursor;
use std::io::{self, Read};
use std::sync::mpsc;
use std::time::Duration;

use super::*;

#[test]
fn bounded_reader_preserves_lines_and_final_unterminated_line() {
    let mut lines = Vec::new();
    read_lines(Cursor::new(b"one\n\nthree"), |line, truncated| {
        lines.push((line.to_vec(), truncated));
    })
    .unwrap();

    assert_eq!(
        lines,
        vec![
            (b"one".to_vec(), false),
            (Vec::new(), false),
            (b"three".to_vec(), false),
        ]
    );
}

#[test]
fn bounded_reader_truncates_one_long_line_and_resumes_at_the_next_newline() {
    let mut input = vec![b'x'; MAX_LINE_BYTES + 32];
    input.push(b'\n');
    input.extend_from_slice(b"next\n");
    let mut lines = Vec::new();
    read_lines(Cursor::new(input), |line, truncated| {
        lines.push((line.len(), truncated));
    })
    .unwrap();

    assert_eq!(lines, vec![(MAX_LINE_BYTES, true), (4, false)]);
}

#[test]
fn drain_wait_is_bounded_and_observes_late_completion() {
    struct BlockingReader(mpsc::Receiver<()>);

    impl Read for BlockingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            self.0
                .recv()
                .map_err(|error| io::Error::other(format!("blocked reader released: {error}")))?;
            Ok(0)
        }
    }

    let (release, blocked) = mpsc::channel();
    let drain = Drain::spawn(BlockingReader(blocked), WorkerKind::Downloads, 7);
    assert_eq!(drain.kind(), WorkerKind::Downloads);
    assert!(!drain.wait(Duration::from_millis(20)));
    release.send(()).unwrap();
    assert!(drain.wait(Duration::from_secs(1)));
}
