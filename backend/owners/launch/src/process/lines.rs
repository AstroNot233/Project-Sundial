// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

const MAX_LINE: usize = 16 * 1024;

#[derive(Default)]
pub(super) struct LineFramer {
    bytes: Vec<u8>,
    overflow: bool,
}

impl LineFramer {
    pub(super) fn feed(&mut self, bytes: &[u8], mut line: impl FnMut(&str)) {
        for byte in bytes {
            self.push(*byte, &mut line);
        }
    }

    fn push(&mut self, byte: u8, line: &mut impl FnMut(&str)) {
        if byte == b'\n' {
            self.finish(line);
            return;
        }
        if self.bytes.len() < MAX_LINE {
            self.bytes.push(byte);
        } else {
            self.overflow = true;
        }
    }

    pub(super) fn finish(&mut self, mut line: impl FnMut(&str)) {
        if self.bytes.last() == Some(&b'\r') {
            self.bytes.pop();
        }
        let text = String::from_utf8_lossy(&self.bytes);
        if self.overflow {
            line(&format!("{text} [truncated]"));
        } else {
            line(&text);
        }
        self.bytes.clear();
        self.overflow = false;
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/launch/src/process/lines.rs"]
mod tests;
