// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::modpacks::{
    ModpackGameStage, ModpackGameState, ModpackPackState, ModpackProgressEvent,
};

use crate::i18n::tr;

#[derive(Clone, Copy, Default)]
pub(crate) struct Progress {
    event: ModpackProgressEvent,
}

impl Progress {
    pub(in crate::modpacks) fn update(&mut self, event: ModpackProgressEvent) -> bool {
        if event == self.event {
            return false;
        }
        self.event = event;
        true
    }

    pub(crate) fn message(self, cx: &axlauncher_ui::App) -> String {
        let pack = match self.event.pack {
            ModpackPackState::Planning => tr(cx, "modpacks.progress.planning").into(),
            ModpackPackState::Fetching {
                done_bytes,
                total_bytes,
            } => crate::i18n::interpolate(
                tr(cx, "modpack-attempt.fetching"),
                &[
                    ("done", &mib_number(done_bytes)),
                    ("total", &mib_number(total_bytes)),
                ],
            ),
            ModpackPackState::Downloading {
                processed,
                total,
                done_bytes,
                total_bytes,
            } => download_message(cx, processed, total, done_bytes, total_bytes),
            ModpackPackState::Supplying => tr(cx, "modpacks.progress.verifying").into(),
            ModpackPackState::ManualFiles => tr(cx, "modpacks.progress.manual").into(),
            ModpackPackState::Copying => tr(cx, "modpacks.progress.copying").into(),
            ModpackPackState::Ready => tr(cx, "modpacks.progress.ready").into(),
            ModpackPackState::Failed => tr(cx, "modpacks.progress.failed").into(),
            ModpackPackState::Publishing => return tr(cx, "modpacks.progress.publishing").into(),
        };
        match self.event.game {
            ModpackGameState::Pending => pack,
            ModpackGameState::Preparing(stage) => {
                format!("{pack} · Minecraft ({})", game_message(stage, cx))
            }
            ModpackGameState::Ready => {
                format!("{pack} · {}", tr(cx, "modpacks.progress.game-ready"))
            }
            ModpackGameState::Failed => {
                format!("{pack} · {}", tr(cx, "modpacks.progress.game-failed"))
            }
        }
    }

    pub(crate) fn percent(self) -> Option<f32> {
        let (done, total) = match self.event.pack {
            ModpackPackState::Fetching {
                done_bytes,
                total_bytes,
            }
            | ModpackPackState::Downloading {
                done_bytes,
                total_bytes,
                ..
            } => (done_bytes, total_bytes),
            _ => return None,
        };
        (total > 0).then(|| (done.min(total) as f64 / total as f64 * 100.) as f32)
    }
}

fn game_message(stage: ModpackGameStage, cx: &axlauncher_ui::App) -> String {
    match stage {
        ModpackGameStage::Version => tr(cx, "install.progress.manifest").into(),
        ModpackGameStage::Loader => tr(cx, "install.progress.loader").into(),
        ModpackGameStage::Java => tr(cx, "install.progress.java").into(),
        ModpackGameStage::RuntimeFiles { processed, total } => {
            crate::installation_progress::runtime_files(processed, total, cx)
        }
        ModpackGameStage::Processors => tr(cx, "install.progress.processors").into(),
        ModpackGameStage::CheckingFiles => tr(cx, "install.progress.checking").into(),
        ModpackGameStage::Downloading { processed, total } => crate::i18n::interpolate(
            tr(cx, "install.progress.downloading"),
            &[
                ("processed", &processed.to_string()),
                ("total", &total.to_string()),
            ],
        ),
        ModpackGameStage::Finishing => tr(cx, "install.progress.finishing").into(),
    }
}

fn download_message(
    cx: &axlauncher_ui::App,
    processed: usize,
    total: usize,
    done_bytes: u64,
    total_bytes: u64,
) -> String {
    let processed = processed.to_string();
    let total = total.to_string();
    if total_bytes == 0 {
        return crate::i18n::interpolate(
            tr(cx, "modpacks.progress.downloading-files"),
            &[("processed", &processed), ("total", &total)],
        );
    }
    crate::i18n::interpolate(
        tr(cx, "modpacks.progress.downloading"),
        &[
            ("processed", &processed),
            ("total", &total),
            ("done-size", &mib(done_bytes)),
            ("total-size", &mib(total_bytes)),
        ],
    )
}

fn mib(bytes: u64) -> String {
    format!("{} MiB", mib_number(bytes))
}

pub(crate) fn mib_number(bytes: u64) -> String {
    const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
    format!("{:.1}", bytes as f64 / BYTES_PER_MIB)
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/modpacks/view/progress.rs"]
mod tests;
