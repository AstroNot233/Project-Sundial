// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Channel;
use axlauncher_domain::content::{ProjectRef, VersionRef};

use crate::operations::{PublishedVersion, VersionLookupError};

use super::super::{
    PlanNote, PlanNoteKind, PlanTooLarge, PlannedInstall, Unresolved, UnresolvedReason,
};
use super::{MAX_PLAN_PROJECTS, Need, Traversal};

impl<B> Traversal<B> {
    pub(super) fn admit(
        &mut self,
        project: &ProjectRef,
        already_seen: impl FnMut(&ProjectRef) -> bool,
    ) -> Result<bool, PlanTooLarge> {
        if self.seen.iter().any(already_seen) {
            return Ok(false);
        }
        self.check_capacity()?;
        Ok(self.seen.insert(project.clone()))
    }

    fn check_capacity(&self) -> Result<(), PlanTooLarge> {
        if self.seen.len() + self.unknown.len() >= MAX_PLAN_PROJECTS {
            return Err(PlanTooLarge);
        }
        Ok(())
    }

    pub(super) fn record_unknown(
        &mut self,
        reference: Option<VersionRef>,
        pin: Option<&Result<PublishedVersion, VersionLookupError>>,
    ) -> Result<(), PlanTooLarge> {
        let Some(reference) = reference else {
            return Ok(());
        };
        if self.unknown.contains(&reference) {
            return Ok(());
        }
        self.check_capacity()?;
        let reason = match pin {
            Some(Err(VersionLookupError::Catalog(error))) => {
                tracing::debug!(%error, "could not resolve a pinned dependency");
                UnresolvedReason::Catalog
            }
            _ => UnresolvedReason::ProjectUnavailable,
        };
        self.unknown.insert(reference.clone());
        self.plan.add_unresolved(Unresolved {
            project: None,
            version: Some(reference),
            reason,
        });
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        choice: Result<PublishedVersion, Unresolved>,
        selected: bool,
    ) -> Vec<Need> {
        let version = match choice {
            Ok(version) => version,
            Err(error) => {
                self.plan.add_unresolved(error);
                return Vec::new();
            }
        };
        let Some(download) = version.download else {
            self.plan.add_unresolved(Unresolved {
                project: Some(version.record.project),
                version: Some(version.record.reference),
                reason: UnresolvedReason::ManualOnly,
            });
            return Vec::new();
        };
        if selected && version.record.channel != Channel::Release {
            self.plan.add_note(PlanNote {
                project: version.record.project.clone(),
                kind: PlanNoteKind::PreRelease,
            });
        }
        let next = version
            .record
            .dependencies
            .iter()
            .cloned()
            .filter_map(Need::dependency)
            .collect();
        self.plan.add_install(PlannedInstall {
            record: version.record,
            file_name: version.file_name,
            download,
        });
        next
    }
}
