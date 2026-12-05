// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeSet, HashMap};

use axlauncher_core::desktop::{
    content::{ContentDestination, ContentError, ContentPlan, ProjectRef, ResourceKind},
    instance_model::InstanceKey,
};
use axlauncher_ui::{App, Task};
use futures::future::{FutureExt, LocalBoxFuture, Shared};

pub(crate) mod review;

pub(crate) type CartKey = (InstanceKey, ResourceKind);

#[derive(Clone)]
pub(crate) enum Analysis {
    Plan(AnalysisReply<ContentPlan>),
    Worlds(AnalysisReply<Vec<String>>),
}

type AnalysisReply<T> = Shared<LocalBoxFuture<'static, Result<T, ContentError>>>;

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

#[derive(Default)]
pub(crate) struct ContentCart(HashMap<CartKey, CartContents>);

#[derive(Default)]
struct CartContents {
    projects: BTreeSet<ProjectRef>,
    analysis: Option<(Analysis, Task<()>)>,
}

impl ContentCart {
    pub(crate) fn projects(&self, key: &CartKey) -> impl Iterator<Item = &ProjectRef> {
        self.0
            .get(key)
            .into_iter()
            .flat_map(|cart| cart.projects.iter())
    }

    pub(crate) fn contains(&self, key: &CartKey, project: &ProjectRef) -> bool {
        self.0
            .get(key)
            .is_some_and(|cart| cart.projects.contains(project))
    }

    pub(crate) fn toggle(&mut self, key: CartKey, project: ProjectRef) {
        let cart = self.0.entry(key).or_default();
        if !cart.projects.remove(&project) {
            cart.projects.insert(project);
        }
        cart.analysis = None;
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
            cart.analysis = None;
        }
    }

    pub(crate) fn settled(&mut self, key: &CartKey, projects: &[ProjectRef]) {
        if let Some(pending) = self.0.get_mut(key) {
            pending
                .projects
                .retain(|project| !projects.contains(project));
            pending.analysis = None;
        }
    }

    pub(crate) fn prune(&mut self, live: &std::collections::HashSet<InstanceKey>) {
        self.0
            .retain(|(key, _), cart| live.contains(key) && !cart.projects.is_empty());
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/content_cart.rs"]
mod tests;
