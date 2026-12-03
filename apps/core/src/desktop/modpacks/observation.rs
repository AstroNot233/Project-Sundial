// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Progress and reserved terminal publication for one modpack attempt.

use axlauncher_event::{EventEnvelope, EventOrigin, EventScope, Reservation};

use super::types::{
    ModpackGameStage, ModpackGameState, ModpackInstallTerminal, ModpackPackState,
    ModpackProgressEvent, ModpackTerminalOutcome,
};
use crate::desktop::events::{DesktopEvents, publish_reserved};

const GAME_PROGRESS_STEPS: usize = 100;

pub(super) struct Attempt {
    events: DesktopEvents,
    scope: EventScope,
    terminal: Option<Reservation>,
    progress: ModpackProgressEvent,
    finished: bool,
}

impl Attempt {
    pub(super) fn new(events: &DesktopEvents, scope: EventScope, terminal: Reservation) -> Self {
        let attempt = Self {
            events: events.clone(),
            scope,
            terminal: Some(terminal),
            progress: ModpackProgressEvent::default(),
            finished: false,
        };
        attempt.publish();
        attempt
    }

    pub(super) fn pack(&mut self, pack: ModpackPackState) {
        if self.finished || self.progress.pack == pack {
            return;
        }
        self.progress.pack = pack;
        self.publish();
    }

    pub(super) fn game(&mut self, game: ModpackGameState) {
        if self.finished || self.progress.game == game || !should_publish(game) {
            return;
        }
        self.progress.game = game;
        self.publish();
    }

    fn publish(&self) {
        let event = EventEnvelope::new(self.scope, EventOrigin::System, self.progress);
        if self.events.publish(event).is_none() {
            tracing::trace!("modpack progress sample was not admitted");
        }
    }

    pub(super) fn finish(mut self, outcome: ModpackTerminalOutcome) {
        self.finished = true;
        let Some(terminal) = self.terminal.take() else {
            return;
        };
        let event = terminal.envelope(
            EventOrigin::System,
            ModpackInstallTerminal {
                attempt: self.scope,
                outcome,
            },
            None,
        );
        publish_reserved(terminal, event);
    }
}

fn should_publish(game: ModpackGameState) -> bool {
    match game {
        ModpackGameState::Preparing(ModpackGameStage::Downloading { processed, total }) => {
            processed == total || processed.is_multiple_of((total / GAME_PROGRESS_STEPS).max(1))
        }
        _ => true,
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        let Some(terminal) = self.terminal.take() else {
            return;
        };
        let event = terminal.envelope(
            EventOrigin::System,
            ModpackInstallTerminal {
                attempt: self.scope,
                outcome: ModpackTerminalOutcome::Failed {
                    reason: "The modpack attempt ended before it reported an outcome.".to_owned(),
                },
            },
            None,
        );
        publish_reserved(terminal, event);
    }
}
