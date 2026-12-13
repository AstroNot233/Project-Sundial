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
        .provider_matches(&[hash('e'), matched.clone(), hash('d')])
        .unwrap();
    assert_eq!(matches[0], ProviderMatches::default());
    let both = &matches[1];
    let modrinth = both.modrinth.as_ref().unwrap();
    assert_eq!(modrinth.project, project);
    assert_eq!(modrinth.version, VersionRef::new(PLATFORM, "installed"));
    let file = modrinth.file.as_ref().unwrap();
    assert_eq!(file.sha1, matched);
    assert_eq!(file.sha512.as_deref(), Some("f".repeat(128).as_str()));
    let curseforge = both.curseforge.as_ref().unwrap();
    assert_eq!(curseforge.project, ProjectRef::new(forge, 8));
    assert_eq!(curseforge.version, VersionRef::new(forge, 9));
    assert_eq!(matches[2], ProviderMatches::default());
}

#[test]
fn a_match_carries_only_the_version_file_with_its_digest() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    let local = hash('c');
    let record = version("other-file", 12, hash('d'));
    let lookup = Lookup {
        sha1: local.clone(),
        platform: PLATFORM,
        version: Some(record.reference.clone()),
    };
    session.store(&[record], &[], &[lookup], &[]).unwrap();
    let matches = session.provider_matches(&[local]).unwrap();
    let modrinth = matches[0].modrinth.as_ref().unwrap();
    assert_eq!(modrinth.version, VersionRef::new(PLATFORM, "other-file"));
    assert_eq!(modrinth.file, None);
}

#[test]
fn storing_a_version_again_replaces_its_files() {
    let (_root, index, _) = fixture();
    let session = index.session().unwrap();
    let first = version("replaced", 12, hash('a'));
    session
        .store(std::slice::from_ref(&first), &[], &[], &[])
        .unwrap();
    let second = VersionRecord {
        files: Vec::new(),
        ..first
    };
    session.store(&[second], &[], &[], &[]).unwrap();
    let files: i64 = session
        .connection
        .query_row("SELECT count(*) FROM version_file", [], |row| row.get(0))
        .unwrap();
    assert_eq!(files, 0);
}
