use std::sync::Arc;

use axlauncher_event::EventMetadata;
use axlauncher_state::MinecraftRoot;
use axlauncher_storage::ManagedFile;
use futures::future::BoxFuture;

use super::{
    BTreeSet, DataDir, DownloadOptions, Fixture, ModpackRequest, ModpackTerminalOutcome, block_on,
    discover, fs, options,
};
use crate::desktop::{
    bootstrap::load_startup_with_events,
    installation::{InstallCancellation, InstallTarget, StagedMinecraftPack},
    instance_discovery::discover_root,
    instance_model::InstanceRoot,
    modpacks::install::game::ProgressReporter,
    settings::SettingsRequest,
};

pub(super) fn registered(fixture: &Fixture) -> MinecraftRoot {
    let directory = fixture.root.path().join("minecraft");
    fs::create_dir(&directory).unwrap();
    let (_, client) = load_startup_with_events(fixture.data.clone(), &fixture.events);
    let commit = block_on(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(directory)),
    )
    .unwrap()
    .unwrap();
    commit
        .payload()
        .snapshot()
        .minecraft_roots()
        .next()
        .unwrap()
        .clone()
}

pub(super) fn native_ready(
    _: DataDir,
    target: InstallTarget,
    _: DownloadOptions,
    _: EventMetadata,
    _: InstallCancellation,
    stage: Option<Arc<StagedMinecraftPack>>,
    _: ProgressReporter,
) -> BoxFuture<'static, Result<String, String>> {
    let stage = stage.unwrap();
    let private = stage.staging_path();
    let name = stage.directory().file_name().unwrap().to_str().unwrap();
    let version = target.key();
    fs::write(
        ManagedFile::MinecraftStagedClient(name).path(private),
        b"client",
    )
    .unwrap();
    fs::write(
        ManagedFile::MinecraftVanillaInput.path(private),
        format!(r#"{{"id":"{version}","clientVersion":"{version}"}}"#),
    )
    .unwrap();
    let name = name.to_owned();
    Box::pin(async move { Ok(name) })
}

#[test]
fn scheduler_promotes_a_complete_pack_into_the_selected_minecraft_root() {
    let fixture = Fixture::new(native_ready);
    let root = registered(&fixture);
    let scope = InstanceRoot::Minecraft(root.clone());
    let pack = fixture.pack();
    let request = ModpackRequest::install(
        fixture.data.clone(),
        pack,
        BTreeSet::new(),
        true,
        "Fixture".into(),
        options(),
        Some(root),
    );
    assert!(discover_root(&fixture.data, &scope).instances.is_empty());
    let result = fixture.attempt(request);
    assert!(matches!(
        result.outcome(),
        ModpackTerminalOutcome::Installed { .. }
    ));
    let installed = discover_root(&fixture.data, &scope).instances;
    assert_eq!(installed.len(), 1);
    let location = installed[0].location();
    assert_eq!(
        fs::read(location.directory().join("marker")).unwrap(),
        b"bundled"
    );
    assert!(discover(fixture.profiles()).instances.is_empty());
}
