// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, HashMap};

use axlauncher_core::desktop::{
    content::{ContentDestination, ContentError, ContentPlan, ProjectRef, ResourceKind},
    instance_model::InstanceKey,
};
use axlauncher_ui::{App, Task};
use futures::future::{FutureExt, LocalBoxFuture, Shared};

pub(crate) mod review;
pub(crate) mod rows;

pub(crate) type CartKey = (InstanceKey, ResourceKind);

#[derive(Clone)]
pub(crate) enum Analysis {
    Plan(AnalysisReply<ContentPlan>),
    Worlds(AnalysisReply<Vec<String>>),
}

pub(crate) type AnalysisReply<T> = Shared<LocalBoxFuture<'static, Result<T, ContentError>>>;

impl Analysis {
    pub(crate) fn plan(
        future: impl Future<Output = Result<ContentPlan, ContentError>> + 'static,
    ) -> Self {
        Self::Plan(future.boxed_local().shared())
    }

    pub(crate) fn worlds(
        future: impl Future<Output = Result<Vec<String>, ContentError>> + 'static,
    ) -> Self {
        Self::Worlds(future.boxed_local().shared())
    }

    pub(crate) async fn run(self) {
        match self {
            Self::Plan(reply) => log_prefetch_error(reply.await),
            Self::Worlds(reply) => log_prefetch_error(reply.await),
        }
    }
}

fn log_prefetch_error<T>(result: Result<T, ContentError>) {
    if let Err(error) = result {
        tracing::debug!(%error, "could not prepare content review in the background");
    }
}

pub(crate) fn destination(kind: ResourceKind, world: Option<&str>) -> Option<ContentDestination> {
    Some(match kind {
        ResourceKind::Mod => ContentDestination::Mods,
        ResourceKind::ResourcePack => ContentDestination::ResourcePacks,
        ResourceKind::ShaderPack => ContentDestination::ShaderPacks,
        ResourceKind::DataPack => ContentDestination::DataPacks(world?.to_owned()),
        _ => return None,
    })
}

/// What the install list shows for a project before its plan resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CartEntry {
    pub(crate) name: String,
    pub(crate) icon_url: Option<String>,
    pub(crate) checked: bool,
}

impl CartEntry {
    pub(crate) fn new(name: String, icon_url: Option<String>) -> Self {
        Self {
            name,
            icon_url,
            checked: true,
        }
    }
}

#[derive(Default)]
pub(crate) struct ContentCart(HashMap<CartKey, CartContents>);

#[derive(Default)]
struct CartContents {
    projects: BTreeMap<ProjectRef, CartEntry>,
    analysis: Option<(Analysis, Task<()>)>,
    /// The resolved plan of the current selection, once its analysis finishes.
    plan: Option<ContentPlan>,
    /// Advances on every change, so a late analysis cannot replace a newer one.
    revision: u64,
}

impl CartContents {
    fn changed(&mut self) {
        self.analysis = None;
        self.plan = None;
        self.revision += 1;
    }
}

impl ContentCart {
    pub(crate) fn entries(&self, key: &CartKey) -> impl Iterator<Item = (&ProjectRef, &CartEntry)> {
        self.0
            .get(key)
            .into_iter()
            .flat_map(|cart| cart.projects.iter())
    }

    /// The checked projects, which are the roots of the install plan.
    pub(crate) fn selected(&self, key: &CartKey) -> impl Iterator<Item = &ProjectRef> {
        self.entries(key)
            .filter(|(_, entry)| entry.checked)
            .map(|(project, _)| project)
    }

    pub(crate) fn contains_any(&self, key: &CartKey, refs: &[ProjectRef]) -> bool {
        self.0.get(key).is_some_and(|cart| {
            refs.iter()
                .any(|project| cart.projects.contains_key(project))
        })
    }

    pub(crate) fn toggle_identity(&mut self, key: CartKey, refs: &[ProjectRef], entry: CartEntry) {
        let Some(project) = refs.first() else { return };
        let cart = self.0.entry(key).or_default();
        let mut removed = false;
        for reference in refs {
            removed |= cart.projects.remove(reference).is_some();
        }
        if !removed {
            cart.projects.insert(project.clone(), entry);
        }
        cart.changed();
    }

    pub(crate) fn remove(&mut self, key: &CartKey, project: &ProjectRef) {
        self.update(key, |projects| {
            projects.remove(project);
        });
    }

    pub(crate) fn remove_checked(&mut self, key: &CartKey) {
        self.update(key, |projects| projects.retain(|_, entry| !entry.checked));
    }

    pub(crate) fn clear(&mut self, key: &CartKey) {
        self.update(key, BTreeMap::clear);
    }

    pub(crate) fn set_checked(&mut self, key: &CartKey, project: &ProjectRef, checked: bool) {
        self.update(key, |projects| {
            projects
                .get_mut(project)
                .into_iter()
                .for_each(|entry| entry.checked = checked);
        });
    }

    pub(crate) fn set_all_checked(&mut self, key: &CartKey, checked: bool) {
        self.update(key, |projects| {
            projects
                .values_mut()
                .for_each(|entry| entry.checked = checked);
        });
    }

    fn update(&mut self, key: &CartKey, change: impl FnOnce(&mut BTreeMap<ProjectRef, CartEntry>)) {
        if let Some(cart) = self.0.get_mut(key) {
            change(&mut cart.projects);
            cart.changed();
        }
    }

    pub(crate) fn revision(&self, key: &CartKey) -> u64 {
        self.0.get(key).map_or(0, |cart| cart.revision)
    }

    pub(crate) fn plan(&self, key: &CartKey) -> Option<&ContentPlan> {
        self.0.get(key)?.plan.as_ref()
    }

    /// Keeps a finished plan only when the list has not changed since it started.
    pub(crate) fn resolve(&mut self, key: &CartKey, revision: u64, plan: ContentPlan) {
        if let Some(cart) = self.0.get_mut(key)
            && cart.revision == revision
        {
            cart.plan = Some(plan);
        }
    }

    pub(crate) fn analysis(&self, key: &CartKey) -> Option<&Analysis> {
        self.0
            .get(key)?
            .analysis
            .as_ref()
            .map(|(analysis, _)| analysis)
    }

    pub(crate) fn prefetch(&mut self, key: &CartKey, analysis: Analysis, cx: &App) {
        if let Some(cart) = self.0.get_mut(key) {
            let task = cx.foreground_executor().spawn(analysis.clone().run());
            cart.analysis = Some((analysis, task));
        }
    }

    pub(crate) fn invalidate_analysis(&mut self, key: &CartKey) {
        if let Some(cart) = self.0.get_mut(key) {
            cart.changed();
        }
    }

    pub(crate) fn settled(&mut self, key: &CartKey, projects: &[ProjectRef]) {
        self.update(key, |pending| {
            pending.retain(|project, _| !projects.contains(project));
        });
    }

    pub(crate) fn prune(&mut self, live: &std::collections::HashSet<InstanceKey>) {
        self.0
            .retain(|(key, _), cart| live.contains(key) && !cart.projects.is_empty());
    }
}

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/content_cart.rs"]
mod tests;
