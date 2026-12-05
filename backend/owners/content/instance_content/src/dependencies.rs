// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Dependency, DependencyKind, Platform, ProjectRef};
use axlauncher_spi::{
    curseforge::FileDependency,
    modrinth::{DependencyType, VersionDependency},
};

pub(crate) fn modrinth(dependency: &VersionDependency) -> Option<Dependency> {
    let id = dependency.project_id.as_deref()?;
    let kind = match dependency.dependency_type {
        DependencyType::Required => DependencyKind::Required,
        DependencyType::Optional => DependencyKind::Optional,
        DependencyType::Incompatible => DependencyKind::Incompatible,
        DependencyType::Embedded => DependencyKind::Embedded,
    };
    Some(Dependency {
        project: Some(ProjectRef::new(Platform::Modrinth, id)),
        kind,
    })
}

pub(crate) fn curseforge(dependency: &FileDependency) -> Option<Dependency> {
    let kind = match dependency.relation_type {
        1 => DependencyKind::Embedded,
        2 => DependencyKind::Optional,
        3 => DependencyKind::Required,
        5 => DependencyKind::Incompatible,
        _ => return None,
    };
    Some(Dependency {
        project: Some(ProjectRef::new(Platform::CurseForge, dependency.mod_id)),
        kind,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/dependencies.rs"]
mod tests;
