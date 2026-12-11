// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::collections::BTreeSet;

use axlauncher_content_index::{Dependency, DependencyKind, Target};
use axlauncher_spi::{curseforge as cf, modrinth as mr};
use futures::{StreamExt, stream};

use crate::{
    operations::{
        CandidateError, ChannelPolicy, PublishedVersion, VersionLookup, VersionLookupError,
        compatible_versions, lookup_versions, pick_version,
    },
    ports::{CurseForgeCatalog, ModrinthCatalog},
};

use super::{
    ContentPlan, InstalledFile, InstalledSet, PlanNote, PlanNoteKind, PlanRequest, PlanTooLarge,
    Suggestion, Unresolved, UnresolvedReason, identity::Identity, substitutes,
};

#[path = "expand/root.rs"]
mod root;
#[path = "expand/traversal.rs"]
mod traversal;

const MAX_PLAN_PROJECTS: usize = 256;
const MAX_CONCURRENT: usize = 8;

struct Need {
    project: Option<ProjectRef>,
    version: Option<VersionRef>,
    optional: bool,
    selected: bool,
}

impl Need {
    fn root(project: ProjectRef) -> Self {
        Self {
            project: Some(project),
            version: None,
            optional: false,
            selected: true,
        }
    }

    fn dependency(dependency: Dependency) -> Option<Self> {
        match dependency.kind {
            DependencyKind::Required | DependencyKind::Optional => Some(Self {
                project: dependency.project,
                version: dependency.version,
                optional: dependency.kind == DependencyKind::Optional,
                selected: false,
            }),
            DependencyKind::Embedded | DependencyKind::Incompatible => None,
        }
    }
}

struct Resolver<'a, M, C> {
    modrinth: Option<&'a M>,
    curseforge: &'a C,
    target: Target,
    channel: ChannelPolicy,
    installed: InstalledSet,
    accepted: BTreeSet<ProjectRef>,
    identity: Identity,
}

struct Traversal<B> {
    seen: BTreeSet<ProjectRef>,
    unknown: BTreeSet<VersionRef>,
    plan: ContentPlan<B>,
    accepted: Vec<Need>,
}

enum Lookup {
    Pinned(Box<PublishedVersion>),
    Project(ProjectRef),
}

pub(super) async fn resolve<B>(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    request: PlanRequest<B>,
) -> Result<ContentPlan<B>, PlanTooLarge> {
    let roots = request.roots.into_iter().map(Need::root).collect();
    let resolver = Resolver {
        modrinth,
        curseforge,
        target: request.target,
        channel: request.channel,
        installed: request.installed,
        accepted: request.accepted_optionals.into_iter().collect(),
        identity: Identity::new(request.equivalences),
    };
    let mut traversal = Traversal {
        seen: BTreeSet::new(),
        unknown: BTreeSet::new(),
        plan: ContentPlan::new(request.basis),
        accepted: Vec::new(),
    };
    resolver.walk(&mut traversal, roots).await?;
    let required = traversal.seen.clone();
    while !traversal.accepted.is_empty() {
        let accepted = std::mem::take(&mut traversal.accepted);
        resolver.walk(&mut traversal, accepted).await?;
    }
    traversal.plan.sort();
    traversal.plan.retain_optional(
        |project| {
            let taken = if resolver.accepted.contains(project) {
                &required
            } else {
                &traversal.seen
            };
            !taken.iter().any(|other| resolver.matches(project, other))
                && !resolver.installed(project).is_some_and(|file| file.enabled)
        },
        |left, right| resolver.matches(left, right),
    );
    Ok(traversal.plan)
}

impl<M: ModrinthCatalog, C: CurseForgeCatalog> Resolver<'_, M, C> {
    async fn walk<B>(
        &self,
        state: &mut Traversal<B>,
        mut level: Vec<Need>,
    ) -> Result<(), PlanTooLarge> {
        while !level.is_empty() {
            level = self.expand(state, level).await?;
        }
        Ok(())
    }

    async fn expand<B>(
        &self,
        state: &mut Traversal<B>,
        level: Vec<Need>,
    ) -> Result<Vec<Need>, PlanTooLarge> {
        let ids: BTreeSet<_> = level
            .iter()
            .filter_map(|need| need.version.clone())
            .collect();
        if ids.len() > MAX_PLAN_PROJECTS {
            return Err(PlanTooLarge);
        }
        let pinned = lookup_versions(self.modrinth, self.curseforge, &ids).await;
        let mut pending = Vec::new();
        let mut enables = Vec::new();
        for need in level {
            pending.extend(self.prepare(state, need, &pinned, &mut enables)?);
        }
        let choices = stream::iter(pending.into_iter().map(|(choice, selected)| async move {
            let requested = match &choice {
                Lookup::Project(project) if selected => Some(project.clone()),
                _ => None,
            };
            (self.select(choice, selected).await, selected, requested)
        }))
        .buffered(MAX_CONCURRENT);
        futures::pin_mut!(choices);
        let mut next = self.enable_dependencies(state, enables).await;
        while let Some((choice, selected, requested)) = choices.next().await {
            next.extend(state.record(choice, selected, requested.as_ref()));
        }
        Ok(next)
    }

    fn prepare<B>(
        &self,
        state: &mut Traversal<B>,
        need: Need,
        pins: &VersionLookup,
        enables: &mut Vec<InstalledFile>,
    ) -> Result<Option<(Lookup, bool)>, PlanTooLarge> {
        let pin = need
            .version
            .as_ref()
            .and_then(|reference| pins.get(reference));
        let pinned_project = pin
            .and_then(|result| result.as_ref().ok())
            .map(|version| version.record.project.clone())
            .or_else(|| self.installed_project_for(need.version.as_ref()));
        let Some(project) = need.project.or(pinned_project) else {
            state.record_unknown(need.version.filter(|_| !need.optional), pin)?;
            return Ok(None);
        };
        if need.optional {
            self.record_suggestion(state, project, need.version);
            return Ok(None);
        }
        if !state.admit(&project, |other| self.matches(&project, other))? {
            return Ok(None);
        }
        let installed = self.installed(&project);
        if let Some(file) = installed.filter(|file| file.enabled) {
            state.plan.add_installed(file.clone());
            return Ok(None);
        }
        if let Some(file) = installed {
            enables.push(file.clone());
            return Ok(None);
        }
        let choice = self.pinned_or_project(state, project, need.version, pin);
        Ok(Some((choice, need.selected)))
    }

    async fn enable_dependencies<B>(
        &self,
        state: &mut Traversal<B>,
        enables: Vec<InstalledFile>,
    ) -> Vec<Need> {
        let ids = enables
            .iter()
            .filter_map(|file| file.version.clone())
            .collect();
        let versions = lookup_versions(self.modrinth, self.curseforge, &ids).await;
        enables
            .into_iter()
            .flat_map(|file| state.record_enable(file, &versions))
            .collect()
    }

    fn record_suggestion<B>(
        &self,
        state: &mut Traversal<B>,
        project: ProjectRef,
        version: Option<VersionRef>,
    ) {
        if self.accepted.contains(&project)
            && !state.seen.iter().any(|seen| self.matches(&project, seen))
            && self.installed(&project).is_none_or(|file| !file.enabled)
        {
            let mut need = Need::root(project.clone());
            need.version.clone_from(&version);
            state.accepted.push(need);
        }
        state.plan.add_suggestion(Suggestion { project, version });
    }

    fn installed(&self, project: &ProjectRef) -> Option<&InstalledFile> {
        self.installed
            .0
            .iter()
            .filter(|file| self.matches(project, &file.project))
            .min_by_key(|file| (!file.enabled, &file.path))
    }

    fn matches(&self, project: &ProjectRef, other: &ProjectRef) -> bool {
        self.identity.matches(project, other)
            || substitutes::counterpart(&self.target, project)
                .is_some_and(|alternative| self.identity.matches(&alternative, other))
    }

    fn installed_project_for(&self, version: Option<&VersionRef>) -> Option<ProjectRef> {
        let version = version?;
        self.installed
            .0
            .iter()
            .find(|file| file.version.as_ref() == Some(version))
            .map(|file| file.project.clone())
    }

    fn pinned_or_project<B>(
        &self,
        state: &mut Traversal<B>,
        project: ProjectRef,
        requested: Option<VersionRef>,
        pin: Option<&Result<PublishedVersion, VersionLookupError>>,
    ) -> Lookup {
        if let Some(Ok(version)) = pin
            && version.belongs_to(&project)
            && pick_version(
                std::slice::from_ref(version),
                &self.target,
                ChannelPolicy::Alpha,
            )
            .is_some()
        {
            return Lookup::Pinned(Box::new(version.clone()));
        }
        if requested.is_some() {
            state.plan.add_note(PlanNote {
                project: project.clone(),
                kind: PlanNoteKind::PinnedFallback,
            });
        }
        Lookup::Project(project)
    }

    async fn select(&self, lookup: Lookup, selected: bool) -> Result<PublishedVersion, Unresolved> {
        let project = match lookup {
            Lookup::Pinned(version) => return Ok(*version),
            Lookup::Project(project) => project,
        };
        if selected {
            return self.select_root(&project).await;
        }
        if let Some(version) = self.choose_dependency(&project).await {
            return Ok(version);
        }
        self.choose(&project, false).await
    }

    async fn choose_dependency(&self, project: &ProjectRef) -> Option<PublishedVersion> {
        let modern = self
            .identity
            .counterparts(project)
            .filter(|candidate| candidate.platform() == Some(Platform::Modrinth));
        let preferred =
            stream::iter(modern).filter_map(|candidate| self.downloadable(candidate, false));
        futures::pin_mut!(preferred);
        if let Some(version) = preferred.next().await {
            return Some(version);
        }
        let alternative = substitutes::counterpart(&self.target, project)?;
        self.downloadable(&alternative, false).await
    }

    async fn downloadable(&self, project: &ProjectRef, selected: bool) -> Option<PublishedVersion> {
        self.choose(project, selected)
            .await
            .ok()
            .filter(|version| version.download.is_some())
    }

    async fn choose(
        &self,
        project: &ProjectRef,
        selected: bool,
    ) -> Result<PublishedVersion, Unresolved> {
        let unresolved = |reason| Unresolved {
            project: Some(project.clone()),
            version: None,
            reason,
        };
        let versions = compatible_versions(self.modrinth, self.curseforge, project, &self.target)
            .await
            .map_err(|error| unresolved(catalog_reason(error)))?;
        let channels = if selected {
            &[self.channel, ChannelPolicy::Beta, ChannelPolicy::Alpha][..]
        } else {
            std::slice::from_ref(&self.channel)
        };
        channels
            .iter()
            .find_map(|channel| pick_version(&versions, &self.target, *channel))
            .cloned()
            .ok_or_else(|| unresolved(UnresolvedReason::NoCompatibleVersion))
    }
}

fn catalog_reason(error: CandidateError) -> UnresolvedReason {
    match error {
        CandidateError::Modrinth(mr::CatalogError::NotFound)
        | CandidateError::CurseForge(cf::CatalogError::NotFound) => {
            UnresolvedReason::ProjectUnavailable
        }
        _ => {
            tracing::debug!(%error, "could not list compatible mod versions");
            UnresolvedReason::Catalog
        }
    }
}
