use std::io::Cursor;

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
