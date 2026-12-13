// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Slash-separated path patterns for the export rule table.
//!
//! `*` matches within one segment and a `**` segment matches any number of
//! segments. A trailing slash names a directory and matches every file below it.

/// Whether a file path matches one rule pattern.
pub(super) fn matches(pattern: &str, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    match pattern.strip_suffix('/') {
        Some(directory) => {
            let pattern: Vec<&str> = directory.split('/').collect();
            (1..segments.len()).any(|end| segments_match(&pattern, &segments[..end]))
        }
        None => {
            let pattern: Vec<&str> = pattern.split('/').collect();
            segments_match(&pattern, &segments)
        }
    }
}

/// Whether the path or one of its ancestors matches, ignoring ASCII case.
pub(super) fn covers(pattern: &str, path: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    let path = path.to_ascii_lowercase();
    let pattern: Vec<&str> = pattern.split('/').collect();
    let segments: Vec<&str> = path.split('/').collect();
    (1..=segments.len()).any(|end| segments_match(&pattern, &segments[..end]))
}

fn segments_match(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| segments_match(rest, &path[skip..])),
        Some((segment, rest)) => path
            .split_first()
            .is_some_and(|(name, tail)| wildcard(segment, name) && segments_match(rest, tail)),
    }
}

/// Matches one segment where each `*` stands for any run of characters.
fn wildcard(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(start) => rest = &rest[start + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}
