// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content::{ContentSelection, SetEnabledOutcome};
use axlauncher_ui::{App, Context, NotificationType, Window, WindowExt, quiet_toast};

use crate::i18n::{interpolate, tr};

use super::{ContentFeedback, ContentIndexDebug};

impl ContentIndexDebug {
    pub(super) fn set_entry_enabled(
        &mut self,
        path: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.mutation_disabled() {
            self.explain_block(window, cx);
            return;
        }
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.relative_path == path)
        else {
            return;
        };
        if entry.enabled == enabled {
            return;
        }
        let work = service.set_enabled(instance, ContentSelection::from(entry), enabled);
        self.watch_operation(work, window, cx, move |panel, outcome, window, cx| {
            panel.report_enabled(outcome, enabled, window, cx);
        });
    }

    fn report_enabled(
        &self,
        outcome: SetEnabledOutcome,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if outcome != SetEnabledOutcome::Applied {
            let message = toggle_error(outcome, cx);
            window.push_notification(quiet_toast(NotificationType::Error, message, cx), cx);
            return;
        }
        let key = if enabled {
            "content-index.enabled-result"
        } else {
            "content-index.disabled-result"
        };
        cx.emit(ContentFeedback(tr(cx, key).into()));
    }
}

fn toggle_error(outcome: SetEnabledOutcome, cx: &App) -> String {
    let key = match outcome {
        SetEnabledOutcome::Changed => "content-index.file-changed",
        SetEnabledOutcome::InUse => "content-index.files-busy",
        SetEnabledOutcome::TargetExists => "content-index.target-exists",
        SetEnabledOutcome::Failed(reason) => {
            return interpolate(
                tr(cx, "content-index.operation-error"),
                &[("reason", &reason)],
            );
        }
        SetEnabledOutcome::Applied => unreachable!("a successful toggle has no error message"),
    };
    tr(cx, key).into()
}
