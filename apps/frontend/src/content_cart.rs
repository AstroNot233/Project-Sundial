// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeSet, HashMap};

use axlauncher_core::desktop::{
    content::{ContentDestination, ProjectRef},
    instance_model::InstanceKey,
};

pub(crate) mod review;

pub(crate) type CartKey = (InstanceKey, ContentDestination);

#[derive(Default)]
pub(crate) struct ContentCart(HashMap<CartKey, BTreeSet<ProjectRef>>);

impl ContentCart {
    pub(crate) fn projects(&self, key: &CartKey) -> impl Iterator<Item = &ProjectRef> {
        self.0.get(key).into_iter().flatten()
    }

    pub(crate) fn contains(&self, key: &CartKey, project: &ProjectRef) -> bool {
        self.0
            .get(key)
            .is_some_and(|projects| projects.contains(project))
    }

    pub(crate) fn toggle(&mut self, key: CartKey, project: ProjectRef) {
        let projects = self.0.entry(key).or_default();
        if !projects.remove(&project) {
            projects.insert(project);
        }
    }

    pub(crate) fn settled(&mut self, key: &CartKey, projects: &[ProjectRef]) {
        if let Some(pending) = self.0.get_mut(key) {
            pending.retain(|project| !projects.contains(project));
        }
    }

    pub(crate) fn prune(&mut self, live: &std::collections::HashSet<InstanceKey>) {
        self.0
            .retain(|(key, _), projects| live.contains(key) && !projects.is_empty());
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/content_cart.rs"]
mod tests;
