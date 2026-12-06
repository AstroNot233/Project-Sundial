// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn catalogs_have_the_same_nonempty_keys_and_named_arguments() {
    let source = &CATALOGS[SOURCE_LOCALE];
    for (locale, catalog) in CATALOGS.iter() {
        assert!(source.keys().eq(catalog.keys()), "{locale}");
        assert_catalog_arguments(locale, source, catalog);
    }
}

fn assert_catalog_arguments(locale: &str, source: &Catalog, catalog: &Catalog) {
    for (key, message) in catalog {
        assert!(!message.trim().is_empty(), "{locale}: {key}");
        assert_eq!(
            arguments(&source[key]),
            arguments(message),
            "{locale}: {key}"
        );
    }
}

fn arguments(message: &str) -> Vec<&str> {
    let mut names = message
        .split('{')
        .skip(1)
        .map(name_before_closing_brace)
        .collect::<Vec<_>>();
    names.sort_unstable();
    names
}

fn name_before_closing_brace(part: &str) -> &str {
    let name = part.split_once('}').map_or(part, |(name, _)| name);
    assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
    name
}

#[test]
fn a_locale_tag_selects_its_own_catalog() {
    let key = "navigation.settings";
    assert_eq!(text("en-US", key), "Settings");
    assert_eq!(text("zh-CN", key), "设置");
}

#[test]
fn an_unknown_locale_tag_falls_back_to_the_source_catalog() {
    let key = "navigation.settings";
    assert_eq!(text("de-DE", key), "Settings");
    assert_eq!(text("", key), "Settings");
}

#[test]
fn a_missing_or_unknown_key_falls_back_to_itself() {
    assert_eq!(text("zh-CN", "no.such.key"), "no.such.key");
    assert_eq!(text("de-DE", "no.such.key"), "no.such.key");
}

#[test]
fn named_arguments_can_be_reordered_without_expanding_their_values() {
    assert_eq!(
        interpolate(
            "{right}：{left} / {right}",
            &[("left", "{right}"), ("right", "2")]
        ),
        "2：{right} / 2",
    );
}

#[test]
fn an_unmatched_placeholder_stays_verbatim() {
    assert_eq!(
        interpolate("{left} and {right}", &[("left", "1")]),
        "1 and {right}"
    );
    assert_eq!(interpolate("open { brace", &[]), "open { brace");
}
