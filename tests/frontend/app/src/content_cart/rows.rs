// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn fallback_install_belongs_to_the_picked_project() {
    let requested = ProjectRef::new(Platform::Modrinth, "requested");
    let installed = ProjectRef::new(Platform::CurseForge, 42);
    let notes = [PlanNote {
        project: installed.clone(),
        kind: PlanNoteKind::SourceFallback {
            requested: requested.clone(),
        },
    }];
    let installs = [(&installed, "Alternate 2.0")];
    assert_eq!(requested_root(&installed, &notes), Some(&requested));
    assert_eq!(
        planned_version(&requested, installs.into_iter(), &notes),
        Some(RowDetail::Version {
            label: "Alternate 2.0".into(),
            fallback: Some(Platform::CurseForge),
        })
    );
    assert_eq!(
        planned_version(&installed, installs.into_iter(), &notes),
        None
    );
}
