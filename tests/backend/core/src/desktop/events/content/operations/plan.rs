// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::desktop::content::VersionRef;
use axlauncher_instance_content::ports::{
    ByHash, CurseForgeCatalog, FingerprintMatches, ModrinthCatalog,
};
use axlauncher_spi::{curseforge as cf, modrinth as mr};

use axlauncher_state::profile;

use super::*;

pub(in crate::desktop::events::content::operations) async fn fixture(
    instance: ContentInstance,
    roots: &[&str],
) -> ContentPlan {
    fixture_for(instance, ContentDestination::Mods, roots).await
}

pub(in crate::desktop::events::content::operations) async fn fixture_for(
    instance: ContentInstance,
    destination: ContentDestination,
    roots: &[&str],
) -> ContentPlan {
    let target = instance.target_for(destination.kind()).unwrap().unwrap();
    let basis = content_basis(instance.game_directory(), &destination).unwrap();
    let resolved = plan::plan(
        Some(&Catalog),
        &Catalog,
        PlanRequest {
            roots: roots
                .iter()
                .map(|root| ProjectRef::new(Platform::Modrinth, root))
                .collect(),
            accepted_optionals: Vec::new(),
            target: target.clone(),
            channel: ChannelPolicy::Release,
            basis,
            installed: InstalledSet::default(),
            equivalences: Vec::new(),
        },
    )
    .await
    .unwrap();
    ContentPlan(Arc::new(Plan {
        instance,
        destination,
        target,
        resolved: resolved.into_parts(),
        projects: BTreeMap::new(),
    }))
}

struct Catalog;

impl ModrinthCatalog for Catalog {
    async fn project_versions(
        &self,
        project: &mr::ProjectKey,
        filters: &mr::VersionFilters,
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        let id = project.as_str();
        Ok(vec![mr::Version {
            id: id.into(),
            project_id: id.into(),
            name: id.into(),
            version_number: id.into(),
            version_type: mr::VersionType::Release,
            date_published: "2026-02-01T00:00:00Z".into(),
            game_versions: vec!["1.21.11".into()],
            loaders: filters.loaders.clone(),
            files: vec![mr::VersionFile {
                filename: if filters.loaders == ["fabric"] {
                    format!("{id}.jar")
                } else {
                    format!("{id}.zip")
                },
                url: "https://cdn.modrinth.com/mod.jar".into(),
                size: 3,
                primary: true,
                file_type: None,
                hashes: mr::VersionHashes {
                    sha1: Some("a9993e364706816aba3e25717850c26c9cd0d89d".into()),
                    sha512: Some(
                        concat!(
                            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
                            "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
                        )
                        .into(),
                    ),
                },
            }],
            changelog: None,
            changelog_url: None,
            author_id: None,
            status: None,
            featured: None,
            downloads: None,
            dependencies: Vec::new(),
        }])
    }
    async fn versions_by_id(
        &self,
        _: &[mr::VersionId],
    ) -> Result<Vec<mr::Version>, mr::CatalogError> {
        unreachable!()
    }
    async fn versions(&self, _: &[String]) -> Result<ByHash<mr::Version>, mr::CatalogError> {
        unreachable!()
    }
    async fn projects(&self, _: &[mr::ProjectKey]) -> Result<Vec<mr::Project>, mr::CatalogError> {
        unreachable!()
    }
    async fn teams(&self, _: &[mr::TeamId]) -> Result<Vec<Vec<mr::Member>>, mr::CatalogError> {
        unreachable!()
    }
    async fn organizations(
        &self,
        _: &[mr::ProjectKey],
    ) -> Result<Vec<mr::Organization>, mr::CatalogError> {
        unreachable!()
    }
    async fn updates(
        &self,
        _: &[String],
        _: &mr::UpdateFilters,
    ) -> Result<ByHash<Vec<mr::Version>>, mr::CatalogError> {
        unreachable!()
    }
}

impl CurseForgeCatalog for Catalog {
    async fn project_files(
        &self,
        _: u32,
        _: &cf::FileFilters,
        _: cf::PageRequest,
    ) -> Result<cf::Page<cf::File>, cf::CatalogError> {
        unreachable!()
    }
    fn configured(&self) -> bool {
        false
    }
    async fn fingerprints(&self, _: &[u32]) -> Result<FingerprintMatches, cf::CatalogError> {
        unreachable!()
    }
    async fn projects(&self, _: &[u32]) -> Result<Vec<cf::Mod>, cf::CatalogError> {
        unreachable!()
    }
    async fn files(&self, _: &[u32]) -> Result<Vec<cf::File>, cf::CatalogError> {
        unreachable!()
    }
}

#[tokio::test]
async fn a_manually_added_archive_is_identified_before_dependency_planning() {
    use axlauncher_content_index::ContentIndex;
    use axlauncher_storage::{DataDir, DataPath, ManagedFile};

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    profile::create(
        profiles,
        "Mods",
        profile::Game::new("1.21.11").with_loader("fabric", None),
    )
    .unwrap();
    let instance = ContentInstance::new(&profile::discover(profiles).instances.remove(0));
    let directory = instance.game_directory();
    let mods = ManagedFile::InstanceMods.path(directory);
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("manually-added.jar"), b"abc").unwrap();

    let candidate = fixture(instance.clone(), &["example"]).await;
    let record = &candidate.downloads()[0].record;
    let index = ContentIndex::new(&data);
    let hash = record.primary_sha1.clone().unwrap();
    let (basis, installed, equivalences) = inventory(
        &data,
        &instance,
        &ContentDestination::Mods,
        |hashes| async move {
            assert_eq!(hashes.len(), 1);
            cache_identified_archive(&index, record, hash);
            Ok(())
        },
    )
    .await
    .unwrap();

    let target = candidate.placement().2.clone();
    let result = plan::plan(
        Some(&Catalog),
        &Catalog,
        PlanRequest {
            roots: vec![record.project.clone()],
            accepted_optionals: Vec::new(),
            channel: channel(&target),
            target,
            basis,
            installed,
            equivalences,
        },
    )
    .await
    .unwrap();
    assert!(result.install().is_empty());
    assert_eq!(
        result.satisfied()[0].path.as_str(),
        "mods/manually-added.jar"
    );
}

#[tokio::test]
async fn discover_reads_enabled_projects_from_the_live_install_destination() {
    use crate::desktop::content::ContentClient;
    use crate::desktop::events::DesktopEvents;
    use axlauncher_storage::{DataPath, ManagedFile};

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    profile::create(
        profiles,
        "Mods",
        profile::Game::new("1.21.11").with_loader("fabric", None),
    )
    .unwrap();
    let instance = ContentInstance::new(&profile::discover(profiles).instances.remove(0));
    let mods = ManagedFile::InstanceMods.path(instance.game_directory());
    std::fs::create_dir_all(&mods).unwrap();
    let archive = mods.join("added-outside-launcher.jar");
    std::fs::write(&archive, b"abc").unwrap();
    let candidate = fixture(instance.clone(), &["example"]).await;
    let record = &candidate.downloads()[0].record;
    let forge = seed_discover_identities(&data, record);

    let bus = axlauncher_event::EventBus::new(axlauncher_event::BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus, &tokio::runtime::Handle::current());
    let service = ContentClient::new(&events).bind(data);
    let installed = service
        .installed_projects(&instance, ContentDestination::Mods, None)
        .await
        .unwrap()
        .unwrap();
    assert!(installed.contains(&record.project));
    assert!(installed.contains(&forge));
    assert!(!installed.has_unchecked_files(Platform::CurseForge));
    assert_unchanged_focus_skips_the_inspection(&service, &instance, installed).await;
    assert!(
        !service
            .installed_projects(&instance, ContentDestination::ResourcePacks, None)
            .await
            .unwrap()
            .unwrap()
            .contains(&record.project)
    );
    std::fs::rename(&archive, archive.with_extension("jar.disabled")).unwrap();
    assert!(
        !service
            .installed_projects(&instance, ContentDestination::Mods, None)
            .await
            .unwrap()
            .unwrap()
            .contains(&record.project)
    );
}

async fn assert_unchanged_focus_skips_the_inspection(
    service: &DesktopContent,
    instance: &ContentInstance,
    installed: crate::desktop::content::InstalledProjects,
) {
    let _writer = service
        .tasks
        .admit_operation(instance.game_directory())
        .unwrap();
    let focused = service
        .installed_projects(
            instance,
            ContentDestination::Mods,
            Some(Arc::new(installed)),
        )
        .await
        .unwrap();
    assert!(focused.is_none());
}

fn seed_discover_identities(
    data: &DataDir,
    record: &axlauncher_content_index::VersionRecord,
) -> ProjectRef {
    let index = ContentIndex::new(data);
    let hash = record.primary_sha1.clone().unwrap();
    cache_identified_archive(&index, record, hash.clone());
    let mut forge = record.clone();
    // Ambiguous historical pairs must not hide a direct match for the current file.
    for id in [18, 19] {
        forge.reference = VersionRef::new(Platform::CurseForge, id);
        forge.project = ProjectRef::new(Platform::CurseForge, id);
        let lookup = axlauncher_content_index::Lookup {
            sha1: hash.clone(),
            platform: Platform::CurseForge,
            version: Some(forge.reference.clone()),
        };
        index
            .session()
            .unwrap()
            .store(std::slice::from_ref(&forge), &[], &[lookup], &[])
            .unwrap();
    }
    forge.project
}

fn cache_identified_archive(
    index: &axlauncher_content_index::ContentIndex,
    record: &axlauncher_content_index::VersionRecord,
    sha1: axlauncher_content_index::Sha1,
) {
    index
        .session()
        .unwrap()
        .store(
            std::slice::from_ref(record),
            &[],
            &[axlauncher_content_index::Lookup {
                sha1,
                platform: Platform::Modrinth,
                version: Some(record.reference.clone()),
            }],
            &[],
        )
        .unwrap();
}
