// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn framing_bounds_lines_and_preserves_partial_utf8() {
    let mut framer = LineFramer::default();
    let mut output = Vec::new();
    framer.feed(b"first\r\n\xe4", |line| output.push(line.to_owned()));
    framer.feed(b"\xb8\xad\xff\n", |line| output.push(line.to_owned()));
    framer.feed(&vec![b'x'; MAX_LINE * 2], |line| {
        output.push(line.to_owned())
    });
    framer.finish(|line| output.push(line.to_owned()));
    assert_eq!(output[0], "first");
    assert_eq!(output[1], "中�");
    assert_eq!(output[2].len(), MAX_LINE + " [truncated]".len());
}
