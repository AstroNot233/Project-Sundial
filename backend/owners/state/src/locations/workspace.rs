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

impl Locations {
    pub fn pending_workspace(&self) -> Option<&PendingWorkspace> {
        self.pending.as_ref()
    }

    pub fn request_workspace(&mut self, from: PathBuf, to: PathBuf, action: WorkspaceAction) {
        self.pending = Some(PendingWorkspace {
            from,
            to,
            action,
            stage: WorkspaceStage::Requested,
        });
    }

    pub fn cancel_workspace_change(&mut self) {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.stage == WorkspaceStage::Requested)
        {
            self.pending = None;
        }
    }

    pub fn apply_workspace_switch(&mut self) -> bool {
        let Some(pending) = self.pending.as_ref() else {
            return false;
        };
        if pending.action != WorkspaceAction::Switch || pending.stage != WorkspaceStage::Requested {
            return false;
        }
        self.workspace = Some(pending.to.clone());
        self.pending = None;
        true
    }

    pub fn mark_workspace_published(&mut self) -> bool {
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        if pending.action != WorkspaceAction::Move || pending.stage != WorkspaceStage::Requested {
            return false;
        }
        self.workspace = Some(pending.to.clone());
        pending.stage = WorkspaceStage::Cleanup;
        true
    }

    pub fn finish_workspace_cleanup(&mut self) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.stage == WorkspaceStage::Cleanup)
        {
            self.pending = None;
            return true;
        }
        false
    }

    pub fn keep_current_workspace(&mut self) -> bool {
        if self.pending.is_some() {
            self.pending = None;
            return true;
        }
        false
    }
}
