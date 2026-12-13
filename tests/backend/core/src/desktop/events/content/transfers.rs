// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::fs;

use axlauncher_content_index::{
    Channel, ContentIndex, Lookup, Sha1, Target, UpdateKey, UpdateRecord,
};
use axlauncher_download_spi::{DownloadJob, ExtraDigest};
use axlauncher_instance_content::{ContentEntry, UpdateState, operations::plan_upgrade_mods};

use super::*;

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

struct Transfer {
    origins: PackOrigins,
    fail: bool,
}

impl FileDownloader for Transfer {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        assert!(self.origins.allows(&job.sources[0].parse().unwrap(), false));
        assert_eq!(job.sha1, Some(SHA1));
        assert_eq!(job.size, Some(3));
        match (self.origins, digest.unwrap()) {
            (PackOrigins::Modrinth, ExtraDigest::Sha512(prefix, suffix)) => {
                assert_eq!(prefix, [1; 32]);
                assert_eq!(suffix, [1; 32]);
            }
            (PackOrigins::CurseForge, ExtraDigest::Md5(hash)) => assert_eq!(hash, [2; 16]),
            _ => panic!("provider used the wrong digest"),
        }
        if self.fail {
            return Err("download failed".into());
        }
        fs::write(job.destination, b"new").unwrap();
        Ok(())
    }
}

fn extra_digest(origins: PackOrigins) -> ExtraDigest {
    match origins {
        PackOrigins::Modrinth => ExtraDigest::sha512([1; 64]),
        _ => ExtraDigest::Md5([2; 16]),
    }
}

fn version(platform: Platform, release: u8, minecraft: &str) -> VersionRecord {
    let name = platform.to_string();
    let id = format!("{name}-{release}");
    let (reference, project) = match platform {
        Platform::Modrinth => (
            VersionRef::new(platform, &id),
            ProjectRef::new(platform, "test"),
        ),
        Platform::CurseForge => (
            VersionRef::new(platform, release),
            ProjectRef::new(platform, 5),
        ),
    };
    VersionRecord {
        reference,
        project,
        file_name: Some(format!("{id}.jar")),
        label: id,
        channel: Channel::Release,
        published_at: 0,
        primary_sha1: None,
        loaders: vec!["fabric".into()],
        game_versions: vec![minecraft.into()],
        dependencies: Vec::new(),
        files: Vec::new(),
    }
}

fn fixture(
    index: &ContentIndex,
    target: &Target,
    platform: Platform,
    origin: &str,
) -> (ContentEntry, PublishedVersion) {
    let name = platform.to_string();
    let old = version(platform, 1, "1.20.1");
    let next = version(platform, 2, target.minecraft());
    let hash: Sha1 = match platform {
        Platform::Modrinth => "0000000000000000000000000000000000000001",
        Platform::CurseForge => "0000000000000000000000000000000000000002",
    }
    .parse()
    .unwrap();
    let lookup = Lookup {
        sha1: hash.clone(),
        platform,
        version: Some(old.reference.clone()),
    };
    let update = UpdateRecord {
        key: UpdateKey::new(next.project.clone(), target.clone(), &hash),
        latest: Some(next.reference.clone()),
    };
    index
        .session()
        .unwrap()
        .store(&[old, next.clone()], &[], &[lookup], &[update])
        .unwrap();
    let entry = ContentEntry::local(
        &format!("mods/custom-{name}-1.jar"),
        axlauncher_domain::ResourceKind::Mod,
        3,
        Some(hash),
        true,
        UpdateState::Unchecked,
    );
    let origins = match platform {
        Platform::Modrinth => PackOrigins::Modrinth,
        Platform::CurseForge => PackOrigins::CurseForge,
    };
    let file_name = next.file_name.clone().unwrap();
    let published = PublishedVersion {
        record: next,
        download: Some(DownloadSource {
            url: format!("https://{origin}/{file_name}").parse().unwrap(),
            origins,
            size: 3,
            sha1: Some(SHA1.into()),
            digest: Some(extra_digest(origins)),
            fingerprint: None,
        }),
        file_name,
    };
    (entry, published)
}

#[test]
fn upgrade_stages_verified_provider_downloads_before_replacing_mods() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let staged = StagedProfile::new(data.path(axlauncher_storage::DataPath::Profiles)).unwrap();
    fs::create_dir(staged.directory().join("mods")).unwrap();
    let index = ContentIndex::new(&data);
    let target = Target::new(vec!["fabric".into()], "1.21.1".into(), Channel::Release);
    let [modern, forge] = [
        fixture(&index, &target, Platform::Modrinth, "cdn.modrinth.com"),
        fixture(
            &index,
            &target,
            Platform::CurseForge,
            PackOrigins::CURSEFORGE_EDGE,
        ),
    ];
    let mut versions = BTreeMap::new();
    let mut entries = Vec::new();
    for (entry, version) in [modern, forge] {
        fs::write(staged.directory().join(&entry.relative_path), b"old").unwrap();
        entries.push(entry);
        versions.insert(version.record.reference.clone(), Ok(version));
    }
    let plan = plan_upgrade_mods(&index, entries, Some(&target), false, false, |name| {
        profile::ContentDestination::Mods.accepts(name)
    })
    .unwrap();
    let modern = Transfer {
        origins: PackOrigins::Modrinth,
        fail: false,
    };
    let mut forge = Transfer {
        origins: PackOrigins::CurseForge,
        fail: true,
    };
    let apply = |forge: &Transfer| {
        crate::desktop::on_test_runtime(apply_mod_changes(
            &staged,
            &plan,
            &versions,
            [&modern, forge],
        ))
        .unwrap()
    };

    assert_eq!(apply(&forge), Err("download failed".into()));
    for item in &plan {
        assert_mod(&staged, item.path(), b"old");
    }
    forge.fail = false;
    apply(&forge).unwrap();
    assert_mod(&staged, "mods/custom-modrinth-2.jar", b"new");
    assert_mod(&staged, "mods/custom-curseforge-2.jar", b"new");
    for item in &plan {
        assert!(!staged.directory().join(item.path()).exists());
    }
}

fn assert_mod(staged: &StagedProfile, path: &str, expected: &[u8]) {
    assert_eq!(fs::read(staged.directory().join(path)).unwrap(), expected);
}
