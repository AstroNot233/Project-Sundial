// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Dependency, DependencyKind};
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_spi::{
    curseforge::FileDependency,
    modrinth::{DependencyType, VersionDependency},
};

pub(crate) fn modrinth(dependency: &VersionDependency) -> Option<Dependency> {
    let project = dependency
        .project_id
        .as_ref()
        .map(|id| ProjectRef::new(Platform::Modrinth, id));
    let version = dependency
        .version_id
        .as_ref()
        .map(|id| VersionRef::new(Platform::Modrinth, id));
    if project.is_none() && version.is_none() {
        return None;
    }
    let kind = match dependency.dependency_type {
        DependencyType::Required => DependencyKind::Required,
        DependencyType::Optional => DependencyKind::Optional,
        DependencyType::Incompatible => DependencyKind::Incompatible,
        DependencyType::Embedded => DependencyKind::Embedded,
    };
    Some(Dependency {
        project,
        version,
        kind,
    })
}

pub(crate) fn curseforge(dependency: &FileDependency) -> Option<Dependency> {
    let kind = match dependency.relation_type {
        1 | 6 => DependencyKind::Embedded,
        2 => DependencyKind::Optional,
        3 => DependencyKind::Required,
        5 => DependencyKind::Incompatible,
        _ => return None,
    };
    Some(Dependency {
        project: Some(ProjectRef::new(Platform::CurseForge, dependency.mod_id)),
        version: None,
        kind,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/dependencies.rs"]
mod tests;
