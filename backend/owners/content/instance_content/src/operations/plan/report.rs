// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::VersionRecord;
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};

use crate::operations::DownloadSource;

use super::InstalledFile;

pub struct PlannedInstall {
    pub record: VersionRecord,
    pub file_name: String,
    pub download: DownloadSource,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanNoteKind {
    PreRelease,
    PinnedFallback,
    SourceFallback { requested: ProjectRef },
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
    pub unavailable_fallback: Option<Platform>,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Suggestion {
    pub project: ProjectRef,
    pub version: Option<VersionRef>,
}

pub struct PlanParts<B> {
    pub install: Vec<PlannedInstall>,
    pub enable: Vec<InstalledFile>,
    pub satisfied: Vec<InstalledFile>,
    pub unresolved: Vec<Unresolved>,
    pub optional: Vec<Suggestion>,
    pub notes: Vec<PlanNote>,
    pub total_bytes: u64,
    pub basis: B,
}

pub struct ContentPlan<B>(PlanParts<B>);

impl<B> ContentPlan<B> {
    pub(super) fn new(basis: B) -> Self {
        Self(PlanParts {
            install: Vec::new(),
            enable: Vec::new(),
            satisfied: Vec::new(),
            unresolved: Vec::new(),
            optional: Vec::new(),
            notes: Vec::new(),
            total_bytes: 0,
            basis,
        })
    }

    /// The resolved plan contents for binding to a desktop review session.
    pub fn into_parts(self) -> PlanParts<B> {
        self.0
    }

    pub fn install(&self) -> &[PlannedInstall] {
        &self.0.install
    }
    pub fn enable(&self) -> &[InstalledFile] {
        &self.0.enable
    }
    pub fn satisfied(&self) -> &[InstalledFile] {
        &self.0.satisfied
    }
    pub fn unresolved(&self) -> &[Unresolved] {
        &self.0.unresolved
    }
    pub fn optional(&self) -> &[Suggestion] {
        &self.0.optional
    }
    pub fn notes(&self) -> &[PlanNote] {
        &self.0.notes
    }
    pub fn total_bytes(&self) -> u64 {
        self.0.total_bytes
    }
    pub fn basis(&self) -> &B {
        &self.0.basis
    }

    pub(super) fn add_install(&mut self, planned: PlannedInstall) {
        self.0.total_bytes = self.0.total_bytes.saturating_add(planned.download.size);
        self.0.install.push(planned);
    }

    pub(super) fn add_installed(&mut self, file: InstalledFile) {
        if file.enabled {
            self.0.satisfied.push(file);
        } else {
            self.0.enable.push(file);
        }
    }

    pub(super) fn add_unresolved(&mut self, item: Unresolved) {
        self.0.unresolved.push(item);
    }

    pub(super) fn add_suggestion(&mut self, suggestion: Suggestion) {
        self.0.optional.push(suggestion);
    }

    pub(super) fn add_note(&mut self, note: PlanNote) {
        self.0.notes.push(note);
    }

    pub(super) fn sort(&mut self) {
        self.0
            .install
            .sort_by(|left, right| left.record.project.cmp(&right.record.project));
        self.0
            .enable
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.0
            .enable
            .dedup_by(|left, right| left.path == right.path);
        self.0
            .satisfied
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.0
            .satisfied
            .dedup_by(|left, right| left.path == right.path);
        self.0.unresolved.sort_by(|left, right| {
            (&left.project, &left.version).cmp(&(&right.project, &right.version))
        });
        self.0.optional.sort_unstable();
        self.0.notes.sort_unstable();
        self.0.notes.dedup();
    }

    pub(super) fn retain_optional(
        &mut self,
        mut keep: impl FnMut(&ProjectRef) -> bool,
        matches: impl Fn(&ProjectRef, &ProjectRef) -> bool,
    ) {
        let mut shown = Vec::new();
        self.0.optional.retain(|suggestion| {
            let project = &suggestion.project;
            let show = keep(project) && !shown.iter().any(|other| matches(project, other));
            shown.extend(show.then(|| project.clone()));
            show
        });
    }
}
