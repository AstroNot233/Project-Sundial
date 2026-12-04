// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::installation::{InstallRetry, InstallState};

use crate::i18n::tr;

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

pub(crate) fn runtime_files(processed: usize, total: usize, cx: &axlauncher_ui::App) -> String {
    crate::i18n::interpolate(
        tr(cx, "install.progress.runtime-files"),
        &[
            ("processed", &processed.to_string()),
            ("total", &total.to_string()),
        ],
    )
}
