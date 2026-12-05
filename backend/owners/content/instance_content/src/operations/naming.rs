// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

/// An enabled filename for a replacement, preserving a custom prefix or suffix.
pub fn replacement_name(current: &str, installed: Option<&str>, replacement: &str) -> String {
    let current = jar_stem(current.trim_end_matches(".disabled"));
    let next = jar_stem(replacement);
    let name = match installed.map(jar_stem).filter(|stem| !stem.is_empty()) {
        Some(stem) if current.contains(stem) => current.replacen(stem, next, 1),
        _ => next.to_owned(),
    };
    format!("{name}.jar")
}

fn jar_stem(name: &str) -> &str {
    name.rsplit_once('.')
        .filter(|(_, extension)| extension.eq_ignore_ascii_case("jar"))
        .map_or(name, |(stem, _)| stem)
}
