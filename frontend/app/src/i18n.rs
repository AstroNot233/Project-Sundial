// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The launcher's language setting mapped onto the shared translation package.
//!
//! Catalog embedding, locale-tag lookup and interpolation belong to
//! `axlauncher_i18n`. This module keeps what is specific to the launcher: the
//! `LauncherLanguage` mapping, the active-language global, the toolkit locale
//! and the window refresh after a switch.

use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_i18n::SOURCE_LOCALE;
use axlauncher_ui::{App, kit::Global, set_component_locale};

pub(crate) use axlauncher_i18n::interpolate;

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
    axlauncher_i18n::text(locale(language), key)
}

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/i18n.rs"]
mod tests;
