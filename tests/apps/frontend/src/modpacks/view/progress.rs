// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn event(pack: ModpackPackState, game: ModpackGameState) -> ModpackProgressEvent {
    ModpackProgressEvent { pack, game }
}

#[test]
fn an_unchanged_initial_progress_sample_is_ignored() {
    let mut progress = Progress::default();
    assert!(!progress.update(event(ModpackPackState::Planning, ModpackGameState::Pending,)));
}

#[test]
fn named_game_stages_are_applied() {
    let mut progress = Progress::default();
    assert!(progress.update(event(
        ModpackPackState::Planning,
        ModpackGameState::Preparing(ModpackGameStage::Version),
    )));
    assert_eq!(
        progress.event.game,
        ModpackGameState::Preparing(ModpackGameStage::Version)
    );
}

#[test]
fn intermediate_game_download_ticks_are_filtered() {
    let mut progress = Progress::default();
    assert!(!progress.update(event(
        ModpackPackState::Planning,
        ModpackGameState::Preparing(ModpackGameStage::Downloading {
            processed: 5,
            total: 1_000,
        }),
    )));
}

#[test]
fn the_final_game_download_tick_is_applied() {
    let mut progress = Progress::default();
    assert!(progress.update(event(
        ModpackPackState::Planning,
        ModpackGameState::Preparing(ModpackGameStage::Downloading {
            processed: 1_000,
            total: 1_000,
        }),
    )));
}

#[test]
fn a_pack_change_is_not_lost_when_the_game_tick_is_filtered() {
    let mut progress = Progress::default();
    assert!(progress.update(event(
        ModpackPackState::Ready,
        ModpackGameState::Preparing(ModpackGameStage::Downloading {
            processed: 5,
            total: 1_000,
        }),
    )));
    assert_eq!(progress.event.pack, ModpackPackState::Ready);
    assert_eq!(progress.event.game, ModpackGameState::Pending);
}

#[test]
fn a_pack_only_change_is_applied() {
    let mut progress = Progress::default();
    assert!(progress.update(event(ModpackPackState::Copying, ModpackGameState::Pending,)));
    assert_eq!(progress.event.pack, ModpackPackState::Copying);
}

#[test]
fn the_game_ready_sample_is_applied_after_filtered_ticks() {
    let mut progress = Progress::default();
    assert!(!progress.update(event(
        ModpackPackState::Planning,
        ModpackGameState::Preparing(ModpackGameStage::Downloading {
            processed: 5,
            total: 1_000,
        }),
    )));
    assert!(progress.update(event(ModpackPackState::Planning, ModpackGameState::Ready,)));
    assert_eq!(progress.event.game, ModpackGameState::Ready);
}
