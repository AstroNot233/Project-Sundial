// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_names::NameIndex;
use axlauncher_domain::content::ProjectRef;

use super::equivalences::{project_pairs, unambiguous_pairs};
use super::{DataRoot, Provider};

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

pub(super) type ProjectPair = (ProjectRef, ProjectRef);
pub(super) type HashCandidates = Vec<(String, Vec<String>)>;
pub(super) type HashMatches = BTreeMap<String, String>;

#[derive(Clone, Default)]
pub(super) struct PairMap(BTreeMap<SourceRef, SourceRef>);

impl PairMap {
    pub(super) fn load(paths: Option<&DataRoot>, names: Option<&NameIndex>) -> Self {
        if let Some(paths) = paths {
            match project_pairs(&paths.0) {
                Ok(pairs) => return Self::from_pairs(&pairs),
                Err(error) => tracing::warn!(%error, "could not read catalog project pairs"),
            }
        }
        let embedded = names
            .into_iter()
            .flat_map(NameIndex::pairs)
            .map(|(left, right)| (left.clone(), right.clone()))
            .collect();
        Self::from_pairs(&unambiguous_pairs(embedded))
    }

    pub(super) fn from_pairs(pairs: &[ProjectPair]) -> Self {
        let mut result = Self::default();
        result.extend(pairs);
        result
    }

    pub(super) fn extend(&mut self, pairs: &[ProjectPair]) {
        let refs = pairs.iter().filter_map(|(modern, forge)| {
            SourceRef::from_project(modern).zip(SourceRef::from_project(forge))
        });
        for (modern, forge) in refs {
            self.0.insert(modern.clone(), forge.clone());
            self.0.insert(forge, modern);
        }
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
        match tokio::time::timeout(std::time::Duration::from_secs(10), lookup(*provider, id)).await
        {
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

    pub(super) fn new_pairs(&self, known: &Self) -> Vec<ProjectPair> {
        self.0
            .iter()
            .filter(|(reference, _)| {
                reference.0 == Provider::Modrinth && known.counterpart(reference).is_none()
            })
            .filter_map(|(modern, forge)| modern.project_ref().zip(forge.project_ref()))
            .collect()
    }
}

pub(super) fn accept_hash_pairs(
    candidates: &HashCandidates,
    matches: &HashMatches,
    known: &PairMap,
) -> Vec<ProjectPair> {
    let mut per_project = BTreeMap::<_, BTreeSet<_>>::new();
    for (id, hashes) in candidates {
        per_project
            .entry(id)
            .or_default()
            .extend(hashes.iter().filter_map(|hash| matches.get(hash)));
    }
    let mut claims = BTreeMap::<_, usize>::new();
    for project in per_project.values().flatten() {
        *claims.entry(*project).or_default() += 1;
    }
    per_project
        .into_iter()
        .filter_map(|(id, projects)| {
            let modern = projects.first().filter(|_| projects.len() == 1)?;
            if claims.get(*modern) != Some(&1) {
                return None;
            }
            let modern = SourceRef(Provider::Modrinth, (*modern).clone());
            let forge = SourceRef(Provider::CurseForge, id.clone());
            if known.counterpart(&modern).is_some() || known.counterpart(&forge).is_some() {
                return None;
            }
            modern.project_ref().zip(forge.project_ref())
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/identity.rs"]
mod tests;
