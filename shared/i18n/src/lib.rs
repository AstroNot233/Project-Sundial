// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bundled desktop translation catalogs.
//!
//! The package owns the JSON catalogs, their build-time embedding and lookup by
//! a plain locale tag. It has no dependency on the launcher, its settings type
//! or its UI toolkit, so the same Rust code can move to a separate repository.
//! A caller maps whatever language setting it owns to a locale tag; the frontend
//! keeps that mapping, its active-language global and its window refresh.
//!
//! Lookup falls back to [`SOURCE_LOCALE`] when the requested catalog or key is
//! absent, and finally returns the key itself so a missing message stays
//! visible rather than blank.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use rust_embed::RustEmbed;

/// The locale whose catalog is the source of truth for every message key.
pub const SOURCE_LOCALE: &str = "en-US";

#[derive(RustEmbed)]
#[folder = "locales/"]
struct LocaleFiles;

type Catalog = BTreeMap<String, String>;
static CATALOGS: LazyLock<BTreeMap<String, Catalog>> = LazyLock::new(load_catalogs);

fn load_catalogs() -> BTreeMap<String, Catalog> {
    LocaleFiles::iter()
        .filter_map(|file| {
            let locale = file.strip_suffix(".json")?;
            let asset = LocaleFiles::get(&file).expect("listed locale file is embedded");
            let catalog = serde_json::from_slice(&asset.data)
                .unwrap_or_else(|error| panic!("invalid translation catalog {file}: {error}"));
            Some((locale.to_owned(), catalog))
        })
        .collect()
}

/// The message for `key` in `locale`, falling back to the source catalog and
/// then to the key itself.
///
/// An empty translation counts as missing. The returned text lives for the
/// whole process because the catalogs are embedded.
pub fn text(locale: &str, key: &'static str) -> &'static str {
    CATALOGS
        .get(locale)
        .and_then(|catalog| catalog.get(key))
        .filter(|message| !message.is_empty())
        .or_else(|| CATALOGS[SOURCE_LOCALE].get(key))
        .map_or(key, String::as_str)
}

/// `template` with each `{name}` replaced by the matching argument.
///
/// A placeholder without an argument is kept verbatim, and a value is inserted
/// as data rather than rescanned, so a value that contains `{...}` stays
/// literal.
pub fn interpolate(template: &str, arguments: &[(&str, &str)]) -> String {
    let mut result = String::with_capacity(template.len());
    let mut tail = template;
    while let Some((literal, rest)) = tail.split_once('{') {
        let Some((name, remainder)) = rest.split_once('}') else {
            break;
        };
        result.push_str(literal);
        if let Some((_, value)) = arguments.iter().find(|(argument, _)| *argument == name) {
            result.push_str(value);
        } else {
            result.push('{');
            result.push_str(name);
            result.push('}');
        }
        tail = remainder;
    }
    result.push_str(tail);
    result
}

#[cfg(test)]
#[path = "../../../tests/shared/i18n/src/lib.rs"]
mod tests;
