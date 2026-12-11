// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{
    CurseForgeCatalog, ModrinthCatalog, Platform, ProjectRef, PublishedVersion, Resolver,
    Unresolved, UnresolvedReason,
};
use futures::{StreamExt, stream};

impl<M: ModrinthCatalog, C: CurseForgeCatalog> Resolver<'_, M, C> {
    pub(super) async fn select_root(
        &self,
        project: &ProjectRef,
    ) -> Result<PublishedVersion, Unresolved> {
        let original = match self.choose(project, true).await {
            Ok(version) if version.download.is_some() => return Ok(version),
            Ok(version) => Unresolved {
                project: Some(version.record.project),
                version: Some(version.record.reference),
                reason: UnresolvedReason::ManualOnly,
            },
            Err(error) if error.reason == UnresolvedReason::Catalog => return Err(error),
            Err(error) => error,
        };
        let mut counterparts: Vec<_> = self.identity.counterparts(project).collect();
        counterparts.sort_by_key(|candidate| candidate.platform() != Some(Platform::Modrinth));
        let versions =
            stream::iter(counterparts).filter_map(|candidate| self.downloadable(candidate, true));
        futures::pin_mut!(versions);
        versions.next().await.ok_or(original)
    }
}
