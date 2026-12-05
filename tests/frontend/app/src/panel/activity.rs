// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::LauncherLanguage;
use gpui::TestAppContext;

use super::*;
use crate::i18n::set_language;

#[test]
fn a_recorded_launch_uses_the_active_language_after_switching() {
    let mut log = ActivityLog::new();
    log.record_launch(Path::new("{status}"), "1.21", &Launch::Running);
    let message = &log.entries[0].message;

    let cx = TestAppContext::single();
    cx.update(|cx| set_language(LauncherLanguage::English, cx));
    assert_eq!(
        cx.update(|cx| message.render(cx)),
        "{status} (1.21): Minecraft running"
    );
    cx.update(|cx| set_language(LauncherLanguage::SimplifiedChinese, cx));
    assert_eq!(
        cx.update(|cx| message.render(cx)),
        "{status}（1.21）：Minecraft 正在运行"
    );
    cx.quit();
}
