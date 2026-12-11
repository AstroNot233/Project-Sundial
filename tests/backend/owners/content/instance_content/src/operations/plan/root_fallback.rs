// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn forge() -> ProjectRef {
    ProjectRef::new(Platform::CurseForge, 42)
}

fn fallback_request() -> PlanRequest<u32> {
    let mut request = request(&["root"]);
    request.equivalences.push((reference("root"), forge()));
    request
}

fn counterpart_catalog() -> Catalog {
    Catalog {
        forge: [(
            42,
            json!({
                "id": 101, "modId": 42, "gameId": 432, "displayName": "Forge file",
                "fileName": "example.jar", "fileLength": 3, "isAvailable": true,
                "gameVersions": [GAME, "Fabric"], "fileDate": "2026-02-01T00:00:00Z",
                "releaseType": 1, "hashes": [{ "algo": 1, "value": HASH }],
                "downloadUrl": "https://mediafilez.forgecdn.net/files/0/101/example.jar",
            }),
        )]
        .into(),
        ..Catalog::default()
    }
}

async fn assert_uses_forge(catalog: &Catalog) {
    let plan = plan(Some(catalog), catalog, fallback_request())
        .await
        .unwrap();
    assert!(plan.unresolved().is_empty());
    assert_eq!(plan.install()[0].record.project, forge());
    assert_eq!(
        plan.notes(),
        &[PlanNote {
            project: forge(),
            kind: PlanNoteKind::SourceFallback {
                requested: reference("root")
            }
        }]
    );
}

#[tokio::test]
async fn selected_project_with_no_compatible_version_uses_its_counterpart() {
    assert_uses_forge(&counterpart_catalog()).await;
}

#[tokio::test]
async fn unavailable_selected_project_uses_its_counterpart() {
    let mut catalog = counterpart_catalog();
    catalog.deleted.insert("root".into());
    assert_uses_forge(&catalog).await;
}

#[tokio::test]
async fn missing_download_uses_its_counterpart() {
    let mut catalog = counterpart_catalog();
    let mut manual = version("root", "manual", Vec::new());
    manual["files"] = json!([]);
    catalog.versions.insert("root".into(), vec![manual]);
    assert_uses_forge(&catalog).await;
}

#[tokio::test]
async fn transport_error_keeps_the_selected_source_unresolved() {
    let mut catalog = counterpart_catalog();
    catalog.offline.insert("root".into());
    let plan = plan(Some(&catalog), &catalog, fallback_request())
        .await
        .unwrap();
    assert!(plan.install().is_empty());
    assert!(plan.notes().is_empty());
    assert_eq!(
        plan.unresolved()[0].project.as_ref(),
        Some(&reference("root"))
    );
    assert_eq!(plan.unresolved()[0].reason, UnresolvedReason::Catalog);
}

#[tokio::test]
async fn an_incompatible_counterpart_leaves_the_original_error() {
    let mut catalog = counterpart_catalog();
    catalog.deleted.insert("root".into());
    catalog.forge.get_mut(&42).unwrap()["gameVersions"] = json!(["1.20.1", "Fabric"]);
    let plan = plan(Some(&catalog), &catalog, fallback_request())
        .await
        .unwrap();
    assert!(plan.install().is_empty());
    assert!(plan.notes().is_empty());
    assert_eq!(
        plan.unresolved()[0].project.as_ref(),
        Some(&reference("root"))
    );
    assert_eq!(
        plan.unresolved()[0].reason,
        UnresolvedReason::ProjectUnavailable
    );
}

#[tokio::test]
async fn fallback_catalog_error_preserves_the_original_reason_and_names_the_offline_source() {
    let mut catalog = counterpart_catalog();
    catalog.deleted.insert("root".into());
    catalog.forge_offline = true;
    let plan = plan(Some(&catalog), &catalog, fallback_request())
        .await
        .unwrap();
    let [error] = plan.unresolved() else {
        panic!("expected one unresolved root")
    };
    assert!(plan.install().is_empty());
    assert_eq!(error.project.as_ref(), Some(&reference("root")));
    assert_eq!(error.reason, UnresolvedReason::ProjectUnavailable);
    assert_eq!(error.unavailable_fallback, Some(Platform::CurseForge));
}
