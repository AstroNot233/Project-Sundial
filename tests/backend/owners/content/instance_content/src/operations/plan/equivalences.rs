// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn a_learned_curseforge_alias_satisfies_a_modrinth_dependency() {
    let mut catalog = Catalog::default();
    catalog.versions.insert(
        "root".into(),
        vec![version(
            "root",
            "rootver",
            vec![
                edge(Some("shared"), None, "required"),
                edge(Some("shared-alias"), None, "optional"),
            ],
        )],
    );
    let mut input = request(&["root"]);
    let curseforge = ProjectRef::new(Platform::CurseForge, 12);
    input
        .equivalences
        .push((reference("shared"), curseforge.clone()));
    input
        .equivalences
        .push((reference("shared-alias"), curseforge.clone()));
    input.installed.0.push(InstalledFile {
        project: curseforge.clone(),
        version: None,
        sha1: HASH.parse().unwrap(),
        path: ContentPath::new("mods/shared.jar".into()).unwrap(),
        stamp: FileStamp {
            size: 3,
            mtime_ns: 0,
        },
        enabled: true,
    });
    let result = plan(Some(&catalog), &catalog, input).await.unwrap();
    assert_eq!(projects(&result), ["root"]);
    assert_eq!(result.satisfied()[0].project, curseforge);
    assert!(result.optional().is_empty());
    assert!(result.unresolved().is_empty());
}
