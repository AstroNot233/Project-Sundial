// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{
    CurseForgeCatalog, ModrinthCatalog, Platform, ProjectRef, PublishedVersion, Resolver,
    Unresolved, UnresolvedReason,
};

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
                unavailable_fallback: None,
            },
            Err(error) if error.reason == UnresolvedReason::Catalog => return Err(error),
            Err(error) => error,
        };
        let mut counterparts: Vec<_> = self.identity.counterparts(project).collect();
        counterparts.sort_by_key(|candidate| candidate.platform() != Some(Platform::Modrinth));
        choose_counterpart(counterparts, original, async |candidate| {
            self.choose(candidate, true).await
        })
        .await
    }
}

async fn choose_counterpart(
    counterparts: Vec<&ProjectRef>,
    mut original: Unresolved,
    choose: impl AsyncFn(&ProjectRef) -> Result<PublishedVersion, Unresolved>,
) -> Result<PublishedVersion, Unresolved> {
    for counterpart in counterparts {
        let attempt = choose(counterpart).await;
        if let Some(version) = fallback_version(attempt, counterpart, &mut original) {
            return Ok(version);
        }
    }
    Err(original)
}

fn fallback_version(
    attempt: Result<PublishedVersion, Unresolved>,
    counterpart: &ProjectRef,
    original: &mut Unresolved,
) -> Option<PublishedVersion> {
    match attempt {
        Ok(version) => version.download.is_some().then_some(version),
        Err(error) if error.reason == UnresolvedReason::Catalog => {
            original.unavailable_fallback =
                original.unavailable_fallback.or(counterpart.platform());
            None
        }
        Err(_) => None,
    }
}
