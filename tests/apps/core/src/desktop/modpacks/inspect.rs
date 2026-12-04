use axlauncher_network_spi::{FetchError, Network};
use axlauncher_spi::{LoaderKind, LoaderRequest, LoaderResolution, ModLoader};

use super::{Fixture, VERSION, block_on, game_ready, zip};

const MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/forge";
const COORDINATE: &str = "1.20.1-47.1.5";
const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

struct PublishedBuild;

impl Network for PublishedBuild {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        if url == format!("{MAVEN}/maven-metadata.xml") {
            return Ok(format!(
                "<metadata><versioning><versions><version>{COORDINATE}</version></versions></versioning></metadata>"
            ).into_bytes());
        }
        assert_eq!(
            url,
            format!("{MAVEN}/{COORDINATE}/forge-{COORDINATE}-installer.jar.sha1")
        );
        Ok(SHA1.as_bytes().to_vec())
    }
}

#[test]
fn inspected_curseforge_neoforge_builds_resolve_to_the_same_artifact_as_the_picker() {
    let fixture = Fixture::new(game_ready);
    let provider = axlauncher_loader::provider(PublishedBuild, LoaderKind::NeoForge).unwrap();
    assert_eq!(
        block_on(provider.versions(VERSION)).unwrap()[0].version,
        COORDINATE
    );
    for build in [COORDINATE, "47.1.5"] {
        let archive = fixture.root.path().join(format!("{build}.zip"));
        zip(
            &archive,
            "manifest.json",
            &format!(
                r#"{{
            "name": "Fixture", "manifestType": "minecraftModpack", "manifestVersion": 1,
            "minecraft": {{"version": "{VERSION}", "modLoaders": [{{"id": "neoforge-{build}", "primary": true}}]}}
        }}"#
            ),
        );
        let pack = block_on(fixture.client.inspect(archive)).unwrap();
        let (kind, imported) = pack.loader().unwrap();
        assert_eq!((kind, imported), ("neoforge", build));
        let resolution = block_on(provider.resolve(LoaderRequest {
            game_version: pack.minecraft_version().into(),
            loader_version: Some(imported.into()),
        }))
        .unwrap();
        let LoaderResolution::Installer {
            primary,
            alternate: None,
        } = resolution
        else {
            panic!("expected an installer");
        };
        assert_eq!(
            primary.url,
            format!("{MAVEN}/{COORDINATE}/forge-{COORDINATE}-installer.jar")
        );
        assert_eq!(primary.sha1.as_deref(), Some(SHA1));
    }
}
