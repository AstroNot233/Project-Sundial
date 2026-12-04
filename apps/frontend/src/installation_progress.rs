// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::installation::{InstallRetry, InstallState};
use axlauncher_core::install::prepare::Progress;

use crate::i18n::tr;

const PROGRESS_UPDATES: usize = 100;

pub(crate) fn progress_message(stage: Progress, cx: &axlauncher_ui::App) -> String {
    match stage {
        Progress::Version => tr(cx, "install.progress.manifest").into(),
        Progress::Loader => tr(cx, "install.progress.loader").into(),
        Progress::Processors => tr(cx, "install.progress.processors").into(),
        Progress::RuntimeFiles { processed, total } => runtime_files(processed, total, cx),
        Progress::Java => tr(cx, "install.progress.java").into(),
        Progress::CheckingFiles => tr(cx, "install.progress.checking").into(),
        Progress::Downloading { processed, total } => crate::i18n::interpolate(
            tr(cx, "install.progress.downloading"),
            &[
                ("processed", &processed.to_string()),
                ("total", &total.to_string()),
            ],
        ),
        Progress::Finishing => tr(cx, "install.progress.finishing").into(),
    }
}

pub(crate) fn state_message(state: InstallState, cx: &axlauncher_ui::App) -> String {
    match state {
        InstallState::Requested { .. } | InstallState::Started => {
            tr(cx, "install.progress.starting").into()
        }
        InstallState::Preparing => tr(cx, "install.progress.manifest").into(),
        InstallState::Loader => tr(cx, "install.progress.loader").into(),
        InstallState::Processors => tr(cx, "install.progress.processors").into(),
        InstallState::RuntimeFiles { processed, total } => runtime_files(processed, total, cx),
        InstallState::Processing => tr(cx, "install.progress.java").into(),
        InstallState::Verifying => tr(cx, "install.progress.checking").into(),
        InstallState::Downloading { processed, total } => crate::i18n::interpolate(
            tr(cx, "install.progress.downloading"),
            &[
                ("processed", &processed.to_string()),
                ("total", &total.to_string()),
            ],
        ),
        InstallState::Finalizing => tr(cx, "install.progress.finishing").into(),
        InstallState::Retrying(InstallRetry::Requested) => {
            tr(cx, "install.progress.retrying").into()
        }
        InstallState::Retrying(InstallRetry::JavaProvisioned) => {
            tr(cx, "install.progress.java").into()
        }
    }
}

/// Named phases and the final count reach the view even when file ticks are throttled.
pub(crate) fn should_report(stage: Progress) -> bool {
    match stage {
        Progress::Downloading { processed, total }
        | Progress::RuntimeFiles { processed, total } => {
            processed == total || processed.is_multiple_of((total / PROGRESS_UPDATES).max(1))
        }
        _ => true,
    }
}

pub(crate) fn runtime_files(processed: usize, total: usize, cx: &axlauncher_ui::App) -> String {
    crate::i18n::interpolate(
        tr(cx, "install.progress.runtime-files"),
        &[
            ("processed", &processed.to_string()),
            ("total", &total.to_string()),
        ],
    )
}
