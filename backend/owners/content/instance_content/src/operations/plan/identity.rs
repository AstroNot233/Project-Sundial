// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_domain::content::ProjectRef;

#[derive(Default)]
pub(super) struct Identity {
    parent: BTreeMap<ProjectRef, ProjectRef>,
}

impl Identity {
    pub(super) fn new(pairs: Vec<(ProjectRef, ProjectRef)>) -> Self {
        let mut identities = Self::default();
        for (first, second) in pairs {
            identities.union(first, second);
        }
        identities
    }

    fn union(&mut self, first: ProjectRef, second: ProjectRef) {
        let first = self.root(&first).clone();
        let second = self.root(&second).clone();
        if first < second {
            self.parent.insert(second, first);
        } else if second < first {
            self.parent.insert(first, second);
        }
    }

    fn root<'a>(&'a self, mut project: &'a ProjectRef) -> &'a ProjectRef {
        while let Some(parent) = self.parent.get(project) {
            project = parent;
        }
        project
    }

    pub(super) fn matches(&self, requested: &ProjectRef, candidate: &ProjectRef) -> bool {
        self.root(requested) == self.root(candidate)
    }

    pub(super) fn counterparts<'a>(
        &'a self,
        project: &'a ProjectRef,
    ) -> impl Iterator<Item = &'a ProjectRef> {
        let root = self.root(project);
        std::iter::once(root)
            .chain(
                self.parent
                    .keys()
                    .filter(move |candidate| self.root(candidate) == root),
            )
            .filter(move |candidate| *candidate != project)
    }
}
