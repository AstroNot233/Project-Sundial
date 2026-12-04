// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn modrinth_preserves_version_references_for_all_dependency_kinds() {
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
                version: Some(VersionRef::new(Platform::Modrinth, "version")),
                kind
            })
        );
        dependency.project_id = None;
        let pinned = modrinth(&dependency).unwrap();
        assert_eq!(pinned.project, None);
        assert_eq!(
            pinned.version,
            Some(VersionRef::new(Platform::Modrinth, "version"))
        );
        dependency.version_id = None;
        assert!(modrinth(&dependency).is_none());
    }
}

#[test]
fn curseforge_treats_included_files_as_embedded() {
    for (relation_type, kind) in [
        (1, Some(DependencyKind::Embedded)),
        (2, Some(DependencyKind::Optional)),
        (3, Some(DependencyKind::Required)),
        (4, None),
        (5, Some(DependencyKind::Incompatible)),
        (6, Some(DependencyKind::Embedded)),
        (99, None),
    ] {
        assert_eq!(
            curseforge(&FileDependency {
                mod_id: 123,
                relation_type
            }),
            kind.map(|kind| Dependency {
                project: Some(ProjectRef::new(Platform::CurseForge, 123)),
                version: None,
                kind
            })
        );
    }
}
