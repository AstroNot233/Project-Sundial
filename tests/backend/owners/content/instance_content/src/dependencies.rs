// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn modrinth_uses_project_ids_for_all_dependency_kinds() {
    for (input, kind) in [
        (DependencyType::Required, DependencyKind::Required),
        (DependencyType::Optional, DependencyKind::Optional),
        (DependencyType::Incompatible, DependencyKind::Incompatible),
        (DependencyType::Embedded, DependencyKind::Embedded),
    ] {
        let mut dependency = VersionDependency {
            project_id: Some("project".into()),
            version_id: Some("version".into()),
            file_name: None,
            dependency_type: input,
        };
        assert_eq!(
            modrinth(&dependency),
            Some(Dependency {
                project: Some(ProjectRef::new(Platform::Modrinth, "project")),
                kind
            })
        );
        dependency.project_id = None;
        assert!(modrinth(&dependency).is_none());
    }
}

#[test]
fn curseforge_omits_tools_includes_and_unknown_relations() {
    for (relation_type, kind) in [
        (1, Some(DependencyKind::Embedded)),
        (2, Some(DependencyKind::Optional)),
        (3, Some(DependencyKind::Required)),
        (4, None),
        (5, Some(DependencyKind::Incompatible)),
        (6, None),
        (99, None),
    ] {
        assert_eq!(
            curseforge(&FileDependency {
                mod_id: 123,
                relation_type
            }),
            kind.map(|kind| Dependency {
                project: Some(ProjectRef::new(Platform::CurseForge, 123)),
                kind
            })
        );
    }
}
