// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, DependencyKind};
use axlauncher_domain::content::{ProjectRef, VersionRef};

use crate::operations::{PublishedVersion, VersionLookup, VersionLookupError};

use super::super::{
    InstalledFile, PlanNote, PlanNoteKind, PlanTooLarge, PlannedInstall, Unresolved,
    UnresolvedReason,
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
            unavailable_fallback: None,
        });
        Ok(())
    }

    pub(super) fn record_enable(
        &mut self,
        file: InstalledFile,
        versions: &VersionLookup,
    ) -> Vec<Need> {
        let lookup = file
            .version
            .as_ref()
            .and_then(|version| versions.get(version));
        if let Some(Ok(version)) = lookup.filter(|result| {
            result
                .as_ref()
                .is_ok_and(|version| version.belongs_to(&file.project))
        }) {
            let next = version
                .record
                .dependencies
                .iter()
                .filter(|edge| edge.kind == DependencyKind::Required)
                .cloned()
                .filter_map(Need::dependency)
                .collect();
            self.plan.add_installed(file);
            return next;
        }
        let reason = match lookup {
            Some(Err(VersionLookupError::Catalog(error))) => {
                tracing::debug!(%error, "could not look up the version of a disabled dependency");
                UnresolvedReason::Catalog
            }
            _ => UnresolvedReason::ProjectUnavailable,
        };
        self.plan.add_unresolved(Unresolved {
            project: Some(file.project),
            version: file.version,
            reason,
            unavailable_fallback: None,
        });
        Vec::new()
    }

    pub(super) fn record(
        &mut self,
        choice: Result<PublishedVersion, Unresolved>,
        selected: bool,
        requested: Option<&ProjectRef>,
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
                unavailable_fallback: None,
            });
            return Vec::new();
        };
        if selected && version.record.channel != Channel::Release {
            self.plan.add_note(PlanNote {
                project: version.record.project.clone(),
                kind: PlanNoteKind::PreRelease,
            });
        }
        if let Some(requested) = requested.filter(|project| *project != &version.record.project) {
            self.plan.add_note(PlanNote {
                project: version.record.project.clone(),
                kind: PlanNoteKind::SourceFallback {
                    requested: requested.clone(),
                },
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
