// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::LauncherLanguage;
use gpui::TestAppContext;

use super::*;

#[test]
fn setting_language_changes_lookup_without_changing_keys() {
    let key = "navigation.settings";
    assert_eq!(text(LauncherLanguage::English, key), "Settings");
    assert_eq!(text(LauncherLanguage::SimplifiedChinese, key), "设置");
}

#[test]
fn the_active_language_global_decides_which_catalog_tr_reads() {
    let cx = TestAppContext::single();
    cx.update(|cx| set_language(LauncherLanguage::English, cx));
    assert_eq!(cx.update(|cx| tr(cx, "navigation.settings")), "Settings");
    cx.update(|cx| set_language(LauncherLanguage::SimplifiedChinese, cx));
    assert_eq!(cx.update(|cx| tr(cx, "navigation.settings")), "设置");
    assert_eq!(
        cx.update(|cx| language(cx)),
        LauncherLanguage::SimplifiedChinese
    );
    cx.quit();
}

#[test]
fn an_unknown_key_falls_back_to_the_key_in_every_language() {
    assert_eq!(
        text(LauncherLanguage::English, "no.such.key"),
        "no.such.key"
    );
    assert_eq!(
        text(LauncherLanguage::SimplifiedChinese, "no.such.key"),
        "no.such.key"
    );
}
