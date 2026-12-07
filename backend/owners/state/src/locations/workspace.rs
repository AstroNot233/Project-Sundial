// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Locations;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceAction {
    Move,
    Switch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceStage {
    Requested,
    Cleanup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingWorkspace {
    from: PathBuf,
    to: PathBuf,
    action: WorkspaceAction,
    stage: WorkspaceStage,
}

impl PendingWorkspace {
    pub fn from(&self) -> &Path {
        &self.from
    }
    pub fn to(&self) -> &Path {
        &self.to
    }
    pub fn action(&self) -> WorkspaceAction {
        self.action
    }
    pub fn stage(&self) -> WorkspaceStage {
        self.stage
    }

    pub(crate) fn is_valid(&self, active: Option<&Path>, default: &Path) -> bool {
        let active = active.unwrap_or(default);
        self.from.is_absolute()
            && self.to.is_absolute()
            && self.from != self.to
            && match (self.action, self.stage) {
                (WorkspaceAction::Move, WorkspaceStage::Requested)
                | (WorkspaceAction::Switch, WorkspaceStage::Requested) => self.from == active,
                (WorkspaceAction::Move, WorkspaceStage::Cleanup) => self.to == active,
                (WorkspaceAction::Switch, WorkspaceStage::Cleanup) => false,
            }
    }
}

pub enum WorkspaceChange {
    Request {
        from: PathBuf,
        to: PathBuf,
        action: WorkspaceAction,
    },
    Cancel,
    ApplySwitch,
    Published,
    CleanupFinished,
}

impl Locations {
    pub fn pending_workspace(&self) -> Option<&PendingWorkspace> {
        self.pending.as_ref()
    }

    pub fn change_workspace(&mut self, change: WorkspaceChange) -> bool {
        if let WorkspaceChange::Request { from, to, action } = change {
            self.pending = Some(PendingWorkspace {
                from,
                to,
                action,
                stage: WorkspaceStage::Requested,
            });
            return true;
        }
        let Some(pending) = &mut self.pending else {
            return false;
        };
        match (change, pending.action, pending.stage) {
            (WorkspaceChange::Cancel, _, WorkspaceStage::Requested)
            | (WorkspaceChange::CleanupFinished, WorkspaceAction::Move, WorkspaceStage::Cleanup) => {
                self.pending = None
            }
            (WorkspaceChange::ApplySwitch, WorkspaceAction::Switch, WorkspaceStage::Requested) => {
                self.workspace = Some(pending.to.clone());
                self.pending = None;
            }
            (WorkspaceChange::Published, WorkspaceAction::Move, WorkspaceStage::Requested) => {
                self.workspace = Some(pending.to.clone());
                pending.stage = WorkspaceStage::Cleanup;
            }
            _ => return false,
        }
        true
    }
}
