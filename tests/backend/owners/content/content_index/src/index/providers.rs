// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Reading every provider's cached match for a file.

use super::*;

#[test]
fn provider_matches_report_each_platform_in_input_order() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    let (matched, _, project, _) = add_content(&session);
    let forge = Platform::CurseForge;
    let record = VersionRecord {
        reference: VersionRef::new(forge, 9),
        project: ProjectRef::new(forge, 8),
        ..version("fallback", 12, matched.clone())
    };
    let lookups = [
        Lookup {
            sha1: matched.clone(),
            platform: forge,
            version: Some(record.reference.clone()),
        },
        Lookup {
            sha1: hash('e'),
            platform: forge,
            version: None,
        },
    ];
    session.store(&[record], &[], &lookups, &[]).unwrap();
    let matches = session
        .provider_matches(&[hash('e'), matched, hash('d')])
        .unwrap();
    assert_eq!(matches[0], ProviderMatches::default());
    let both = &matches[1];
    assert_eq!(both.modrinth.as_ref().unwrap().project, project);
    assert_eq!(
        both.modrinth.as_ref().unwrap().version,
        VersionRef::new(PLATFORM, "installed")
    );
    let curseforge = both.curseforge.as_ref().unwrap();
    assert_eq!(curseforge.project, ProjectRef::new(forge, 8));
    assert_eq!(curseforge.version, VersionRef::new(forge, 9));
    assert_eq!(matches[2], ProviderMatches::default());
}
