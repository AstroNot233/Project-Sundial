// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ProjectRef, VersionRecord, VersionRef};

use crate::operations::DownloadSource;

use super::InstalledFile;

pub struct PlannedInstall {
    pub record: VersionRecord,
    pub file_name: String,
    pub download: DownloadSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanNoteKind {
    PreRelease,
    PinnedFallback,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlanNote {
    pub project: ProjectRef,
    pub kind: PlanNoteKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnresolvedReason {
    NoCompatibleVersion,
    ProjectUnavailable,
    ManualOnly,
    Catalog,
}

#[derive(Debug)]
pub struct Unresolved {
    pub project: Option<ProjectRef>,
    pub version: Option<VersionRef>,
    pub reason: UnresolvedReason,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Suggestion {
    pub project: ProjectRef,
    pub version: Option<VersionRef>,
}

pub struct ContentPlan<B> {
    install: Vec<PlannedInstall>,
    enable: Vec<InstalledFile>,
    satisfied: Vec<InstalledFile>,
    unresolved: Vec<Unresolved>,
    optional: Vec<Suggestion>,
    notes: Vec<PlanNote>,
    total_bytes: u64,
    basis: B,
}

impl<B> ContentPlan<B> {
    pub(super) fn new(basis: B) -> Self {
        Self {
            install: Vec::new(),
            enable: Vec::new(),
            satisfied: Vec::new(),
            unresolved: Vec::new(),
            optional: Vec::new(),
            notes: Vec::new(),
            total_bytes: 0,
            basis,
        }
    }

    pub fn install(&self) -> &[PlannedInstall] {
        &self.install
    }
    pub fn enable(&self) -> &[InstalledFile] {
        &self.enable
    }
    pub fn satisfied(&self) -> &[InstalledFile] {
        &self.satisfied
    }
    pub fn unresolved(&self) -> &[Unresolved] {
        &self.unresolved
    }
    pub fn optional(&self) -> &[Suggestion] {
        &self.optional
    }
    pub fn notes(&self) -> &[PlanNote] {
        &self.notes
    }
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }
    pub fn basis(&self) -> &B {
        &self.basis
    }

    pub(super) fn add_install(&mut self, planned: PlannedInstall) {
        self.total_bytes = self.total_bytes.saturating_add(planned.download.size);
        self.install.push(planned);
    }

    pub(super) fn add_installed(&mut self, file: InstalledFile) {
        if file.enabled {
            self.satisfied.push(file);
        } else {
            self.enable.push(file);
        }
    }

    pub(super) fn add_unresolved(&mut self, item: Unresolved) {
        self.unresolved.push(item);
    }

    pub(super) fn add_suggestion(&mut self, suggestion: Suggestion) {
        self.optional.push(suggestion);
    }

    pub(super) fn add_note(&mut self, note: PlanNote) {
        self.notes.push(note);
    }

    pub(super) fn sort(&mut self) {
        self.install
            .sort_by(|left, right| left.record.project.cmp(&right.record.project));
        self.enable
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.enable.dedup_by(|left, right| left.path == right.path);
        self.satisfied
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.satisfied
            .dedup_by(|left, right| left.path == right.path);
        self.unresolved.sort_by(|left, right| {
            (&left.project, &left.version).cmp(&(&right.project, &right.version))
        });
        self.optional.sort_unstable();
        self.optional
            .dedup_by(|left, right| left.project == right.project);
        self.notes.sort_unstable();
        self.notes.dedup();
    }
}
