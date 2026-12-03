// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bundled desktop translations and the active language for each GPUI app.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_ui::{App, kit::Global, set_component_locale};
use rust_embed::RustEmbed;

const SOURCE_LOCALE: &str = "en-US";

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

fn locale(language: LauncherLanguage) -> &'static str {
    match language {
        LauncherLanguage::English => SOURCE_LOCALE,
        LauncherLanguage::SimplifiedChinese => "zh-CN",
    }
}

struct ActiveLanguage(LauncherLanguage);

impl Global for ActiveLanguage {}

pub(crate) fn language(cx: &App) -> LauncherLanguage {
    cx.try_global::<ActiveLanguage>()
        .map(|active| active.0)
        .unwrap_or_default()
}

pub(crate) fn set_language(language: LauncherLanguage, cx: &mut App) {
    if cx
        .try_global::<ActiveLanguage>()
        .is_some_and(|active| active.0 == language)
    {
        return;
    }
    set_component_locale(match locale(language) {
        SOURCE_LOCALE => "en",
        locale => locale,
    });
    cx.set_global(ActiveLanguage(language));
    cx.refresh_windows();
}

pub(crate) fn tr(cx: &App, key: &'static str) -> &'static str {
    text(language(cx), key)
}

pub(crate) fn text(language: LauncherLanguage, key: &'static str) -> &'static str {
    CATALOGS
        .get(locale(language))
        .and_then(|catalog| catalog.get(key))
        .filter(|message| !message.is_empty())
        .or_else(|| CATALOGS[SOURCE_LOCALE].get(key))
        .map_or(key, String::as_str)
}

pub(crate) fn interpolate(template: &str, arguments: &[(&str, &str)]) -> String {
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
#[path = "../../../tests/apps/frontend/src/i18n.rs"]
mod tests;
