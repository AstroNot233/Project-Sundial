// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

pub struct Candidate {
    pub name: String,
    pub content: String,
    pub priority: u8,
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub files: usize,
    pub bytes: usize,
}
pub struct Selected {
    pub name: String,
    pub content: String,
}

pub fn select(files: &[Candidate], limits: Limits) -> Vec<Selected> {
    let mut files = files.iter().collect::<Vec<_>>();
    files.sort_by_key(|file| (file.priority, file.name.as_str()));
    let mut remaining = limits.bytes;
    let mut selected = Vec::new();
    for file in files.into_iter().take(limits.files) {
        if remaining == 0 {
            break;
        }
        let Some(content) = truncate(&file.content, remaining) else {
            break;
        };
        remaining -= content.len();
        selected.push(Selected {
            name: file.name.clone(),
            content,
        });
    }
    selected
}

fn truncate(text: &str, bytes: usize) -> Option<String> {
    if text.len() <= bytes {
        return Some(text.to_owned());
    }
    const BANNER_BUDGET: usize = 48;
    let half = bytes.checked_sub(BANNER_BUDGET)? / 2;
    let mut head = half;
    let mut tail = text.len().saturating_sub(half);
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    let omitted = text[head..tail].lines().count();
    Some(format!(
        "{}\n[{omitted} lines omitted]\n{}",
        &text[..head],
        &text[tail..]
    ))
}
