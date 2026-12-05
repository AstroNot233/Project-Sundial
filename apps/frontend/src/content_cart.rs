// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeSet, HashMap};

use axlauncher_core::desktop::{content::ProjectRef, instance_model::InstanceKey};

pub(crate) mod review;

#[derive(Default)]
pub(crate) struct ContentCart(HashMap<InstanceKey, BTreeSet<ProjectRef>>);

impl ContentCart {
    pub(crate) fn projects(&self, instance: &InstanceKey) -> impl Iterator<Item = &ProjectRef> {
        self.0.get(instance).into_iter().flatten()
    }

    pub(crate) fn contains(&self, instance: &InstanceKey, project: &ProjectRef) -> bool {
        self.0
            .get(instance)
            .is_some_and(|projects| projects.contains(project))
    }

    pub(crate) fn toggle(&mut self, instance: &InstanceKey, project: ProjectRef) {
        let projects = self.0.entry(instance.clone()).or_default();
        if !projects.remove(&project) {
            projects.insert(project);
        }
    }

    pub(crate) fn settled(&mut self, instance: &InstanceKey, projects: &[ProjectRef]) {
        if let Some(pending) = self.0.get_mut(instance) {
            pending.retain(|project| !projects.contains(project));
        }
    }

    pub(crate) fn prune(&mut self, live: &std::collections::HashSet<InstanceKey>) {
        self.0
            .retain(|key, projects| live.contains(key) && !projects.is_empty());
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/content_cart.rs"]
mod tests;
