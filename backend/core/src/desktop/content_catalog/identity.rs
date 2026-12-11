// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_content_names::NameIndex;
use axlauncher_domain::content::ProjectRef;

use super::{
    Provider, SOURCE_TIMEOUT,
    equivalences::{ProjectPair, confirmed_pairs},
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SourceRef(pub Provider, pub String);

impl SourceRef {
    fn from_project(project: &ProjectRef) -> Option<Self> {
        Some(Self(project.platform()?.into(), project.id().to_owned()))
    }

    pub(super) fn project_ref(&self) -> Option<ProjectRef> {
        let platform = self.0.platform()?;
        ProjectRef::parse(&format!("{platform}:{}", self.1))
    }
}

#[derive(Clone, Default)]
pub(super) struct PairMap(BTreeMap<SourceRef, SourceRef>);

impl PairMap {
    pub(super) fn from_names(names: Option<&NameIndex>) -> Self {
        Self::from_pairs(&confirmed_pairs(names))
    }

    pub(super) fn from_pairs(pairs: &[ProjectPair]) -> Self {
        let mut map = BTreeMap::new();
        let refs = pairs.iter().filter_map(|(modern, forge)| {
            SourceRef::from_project(modern).zip(SourceRef::from_project(forge))
        });
        for (modern, forge) in refs {
            map.insert(modern.clone(), forge.clone());
            map.insert(forge, modern);
        }
        Self(map)
    }

    pub(super) fn identity<'a>(&'a self, reference: &'a SourceRef) -> &'a SourceRef {
        self.counterpart(reference)
            .filter(|other| other.0 == Provider::Modrinth)
            .unwrap_or(reference)
    }

    pub(super) fn counterpart(&self, reference: &SourceRef) -> Option<&SourceRef> {
        self.0.get(reference)
    }

    pub(super) async fn details<T>(
        &self,
        reference: &SourceRef,
        lookup: impl AsyncFnOnce(Provider, &str) -> Result<T, String>,
    ) -> Option<T> {
        let SourceRef(provider, id) = self.counterpart(reference)?;
        match tokio::time::timeout(SOURCE_TIMEOUT, lookup(*provider, id)).await {
            Ok(Ok(summary)) => Some(summary),
            Ok(Err(error)) => {
                tracing::debug!(?provider, %error, "could not load counterpart project");
                None
            }
            Err(error) => {
                tracing::debug!(?provider, %error, "counterpart project lookup timed out");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/identity.rs"]
mod tests;
