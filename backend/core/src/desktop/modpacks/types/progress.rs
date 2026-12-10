// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;

use axlauncher_event::{EventCategory, EventPayload, LifecyclePhase};
use axlauncher_install::prepare::Progress as GameProgress;

use crate::desktop::downloads::TaskId;

/// The pack half of a modpack attempt's latest progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModpackPackState {
    #[default]
    Planning,
    Fetching {
        done_bytes: u64,
        total_bytes: u64,
    },
    Downloading {
        processed: usize,
        total: usize,
        done_bytes: u64,
        total_bytes: u64,
    },
    Supplying,
    ManualFiles,
    Copying,
    Ready,
    Failed,
    Publishing,
}

/// The game half of a modpack attempt's latest progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModpackGameState {
    #[default]
    Pending,
    Preparing(ModpackGameStage),
    Ready,
    Failed,
}

/// Installer stages shown while the required game version is prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModpackGameStage {
    Version,
    Downloading { processed: usize, total: usize },
    Loader,
    Java,
    RuntimeFiles { processed: usize, total: usize },
    Processors,
    CheckingFiles,
    Finishing,
}

impl From<GameProgress> for ModpackGameStage {
    fn from(progress: GameProgress) -> Self {
        match progress {
            GameProgress::Version => Self::Version,
            GameProgress::Downloading { processed, total } => {
                Self::Downloading { processed, total }
            }
            GameProgress::Loader => Self::Loader,
            GameProgress::Java => Self::Java,
            GameProgress::RuntimeFiles { processed, total } => {
                Self::RuntimeFiles { processed, total }
            }
            GameProgress::Processors => Self::Processors,
            GameProgress::CheckingFiles => Self::CheckingFiles,
            GameProgress::Finishing => Self::Finishing,
        }
    }
}

/// One latest-value progress sample for an installation attempt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModpackProgressEvent {
    pub task: Option<TaskId>,
    pub pack: ModpackPackState,
    pub game: ModpackGameState,
}

impl EventPayload for ModpackProgressEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Progress;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(in crate::desktop::modpacks) fn progress(
    owner: &crate::desktop::downloads::TaskOwner,
) -> ModpackProgressEvent {
    ModpackProgressEvent {
        task: Some(owner.id()),
        ..ModpackProgressEvent::default()
    }
}
