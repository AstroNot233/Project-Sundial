// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The launcher's language setting mapped onto the shared translation package.
//!
//! Catalog embedding, locale-tag lookup and interpolation belong to
//! `axlauncher_i18n`. The UI crate shares the active locale across features.

use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_i18n::SOURCE_LOCALE;
use axlauncher_ui::{App, interface_locale, set_interface_locale};

pub(crate) use axlauncher_i18n::interpolate;

fn locale(language: LauncherLanguage) -> &'static str {
    match language {
        LauncherLanguage::English => SOURCE_LOCALE,
        LauncherLanguage::SimplifiedChinese => "zh-CN",
    }
}

pub(crate) fn language(cx: &App) -> LauncherLanguage {
    match interface_locale(cx) {
        Some("zh-CN") => LauncherLanguage::SimplifiedChinese,
        _ => LauncherLanguage::English,
    }
}

pub(crate) fn set_language(language: LauncherLanguage, cx: &mut App) {
    set_interface_locale(locale(language), cx);
}

pub(crate) fn tr(cx: &App, key: &'static str) -> &'static str {
    text(language(cx), key)
}

pub(crate) fn text(language: LauncherLanguage, key: &'static str) -> &'static str {
    axlauncher_i18n::text(locale(language), key)
}

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/i18n.rs"]
mod tests;
