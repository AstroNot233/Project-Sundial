//! Exercises the actual desktop executable, copied without its build tree.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axlauncher_storage::{DataDir, DataPath, Document};
use axlauncher_worker::accounts::{Action, Change, Command, Method, Reply};
use axlauncher_worker::{Event, Images, Request, Service, WorkerKind};

#[path = "embedded_workers/accounts.rs"]
mod accounts;
#[path = "embedded_workers/log_files.rs"]
mod log_files;
#[path = "embedded_workers/native_minecraft.rs"]
mod native_minecraft;

use accounts::account_snapshot;

const DEADLINE: Duration = Duration::from_secs(15);
static IMAGES: OnceLock<Images> = OnceLock::new();

struct Fixture {
    root: tempfile::TempDir,
    executable: PathBuf,
    source_executable: PathBuf,
    data: DataDir,
    images: Images,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let executable = PathBuf::from(std::env::var_os("AXLAUNCHER_SMOKE_EXE").unwrap());
        let copied = root.path().join(executable.file_name().unwrap());
        fs::copy(&executable, &copied).unwrap();
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        let data = DataDir::isolated(root.path().join("profile root 雪")).unwrap();
        fs::create_dir(data.identity()).unwrap();
        fs::write(data.path(DataPath::Temp), b"not a directory").unwrap();
        Self {
            root,
            executable: copied,
            source_executable: executable,
            data,
            images: *IMAGES.get_or_init(|| Images::new(image("AXLAUNCHER_ACCOUNT_IMAGE"))),
        }
    }

    fn accounts(&self) -> Service<Reply> {
        Service::for_executable(
            WorkerKind::Accounts,
            self.images.accounts,
            self.executable.clone(),
        )
    }

    fn account(&self, worker: &Service<Reply>, action: Action) -> Request<Reply> {
        worker
            .request(&self.data, Command::new(&self.data, action))
            .unwrap()
    }

    fn wait_for_cleanup(&self) {
        let deadline = Instant::now() + DEADLINE;
        while self.has_extracted_libraries() {
            assert!(
                Instant::now() < deadline,
                "an extracted library was not cleaned up"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn has_extracted_libraries(&self) -> bool {
        match fs::read_dir(self.data.path(DataPath::Cache).join("workers")) {
            Ok(mut entries) => entries.next().is_some(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => panic!("could not inspect worker scratch: {error}"),
        }
    }
}

fn image(variable: &str) -> &'static [u8] {
    fs::read(std::env::var_os(variable).unwrap())
        .unwrap()
        .leak()
}

fn run<Output>(future: impl Future<Output = Output>) -> Output {
    run_for(DEADLINE, future)
}

fn run_for<Output>(limit: Duration, future: impl Future<Output = Output>) -> Output {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async { tokio::time::timeout(limit, future).await.unwrap() })
}

async fn finish<Reply>(request: &mut Request<Reply>) -> Result<(), String> {
    loop {
        match request.next().await.unwrap() {
            Event::Finished(result) => return result,
            Event::Disconnected => {
                return Err("The worker exited before completing the request.".into());
            }
            Event::Reply(_) => (),
        }
    }
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn mismatched_worker_image_is_refused_and_removed() {
    let fixture = Fixture::new();
    let wrong = Images::new(b"not the embedded library");
    let worker = Service::<Reply>::for_executable(
        WorkerKind::Accounts,
        wrong.accounts,
        fixture.executable.clone(),
    );
    let request = worker.request(
        &fixture.data,
        Command::new(&fixture.data, Action::Change(Change::Read)),
    );
    let error = request.err().unwrap();
    assert!(error.contains("worker library does not match the embedded image"));
    assert!(error.contains("restart the launcher"));
    assert!(!fixture.has_extracted_libraries());
    assert!(!fixture.data.document(Document::Accounts).exists());
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn cancelling_browser_sign_in_releases_the_callback_and_account_worker() {
    let fixture = Fixture::new();
    let worker = fixture.accounts();
    let launcher = account_snapshot(&fixture, &worker).launcher();
    let document = fixture.data.document(Document::Accounts);
    let before = fs::read(&document).unwrap();
    let action = || Action::Microsoft {
        launcher,
        method: Method::Browser,
        expected: None,
        proxy: None,
    };
    for _ in 0..2 {
        let mut login = fixture.account(&worker, action());
        run(async {
            assert!(matches!(
                login.next().await,
                Some(Event::Reply(Reply::Browser { .. }))
            ));
            login.cancel();
            assert!(matches!(
                login.next().await,
                Some(Event::Reply(Reply::Cancelled))
            ));
            finish(&mut login).await.unwrap();
        });
        fixture.wait_for_cleanup();
    }
    assert_eq!(fs::read(&document).unwrap(), before);
}

fn assert_seed_map(fixture: &Fixture) {
    use axlauncher_core::desktop::seed_map::{Dimension, Region, Renderer, TILE_SIZE, World};
    fixture
        .images
        .configure_for_executable(fixture.source_executable.clone());
    let data = fixture.data.clone().into();
    let renderer = Renderer::acquire(0).unwrap();
    for (seed, version, dimension, center, expected) in [
        (
            "-3829811542736183482",
            "26.3",
            Dimension::Overworld,
            [68148, 77, 80990],
            188,
        ),
        (
            "856461443495910397",
            "26.2",
            Dimension::End,
            [-371136, 64, -64],
            43,
        ),
        (
            "856461443495910397",
            "26.3",
            Dimension::End,
            [-371136, 64, -64],
            42,
        ),
    ] {
        let [x, y, z] = center;
        let world = World::new(seed, version, dimension, y).unwrap();
        let region = Region {
            x,
            z,
            scale: 1,
            preview: false,
        };
        let tile = run(renderer.render(&data, world, region)).unwrap();
        assert_eq!(tile.pixels[3], expected);
        assert_eq!(tile.pixels.len(), (TILE_SIZE * TILE_SIZE * 4) as usize);
    }
    assert_seed_features(&renderer, &data);
    assert_city_models(&renderer, &data);
    assert_loot_output_limits(&fixture.data);
    assert_profiles(&renderer, &data);
    assert_underground(&renderer, &data);
    drop(renderer);
    fixture.wait_for_cleanup();
}

fn assert_loot_output_limits(data: &DataDir) {
    let worker = axlauncher_worker::seed_map::Renderer::acquire(0).unwrap();
    for rolls in [27, 28] {
        let table = serde_json::json!({
            "pools": [{ "rolls": rolls, "entries": [{ "type": "minecraft:item", "name": "minecraft:bread" }] }],
        });
        let request = serde_json::json!({
            "op": "loot", "seed": "1", "version": 12103, "dimension": 0,
            "loot_seed": "1", "table": table.to_string(),
        });
        let reply = run(worker.call(data, request)).unwrap();
        assert_eq!(reply["items"].as_array().unwrap().len(), 27);
        assert_eq!(reply["truncated"], rolls > 27);
    }
    for count in [8, 9] {
        let subtables = (0..count).map(|index| serde_json::json!({
            "type": "minecraft:loot_table", "value": format!("minecraft:chests/test_{index}"),
        })).collect::<Vec<_>>();
        let table = serde_json::json!({ "pools": [{ "rolls": 1, "entries": subtables }] });
        let request = serde_json::json!({
            "op": "loot", "seed": "1", "version": 12103, "dimension": 0,
            "loot_seed": "1", "table": table.to_string(),
        });
        let reply = run(worker.call(data, request)).unwrap();
        assert_eq!(reply["unresolvedTables"].as_array().unwrap().len(), 8);
        assert_eq!(reply["truncated"], count > 8);
    }
}

fn assert_seed_features(
    renderer: &axlauncher_core::desktop::seed_map::Renderer,
    data: &axlauncher_core::desktop::data::DataRoot,
) {
    use axlauncher_core::desktop::seed_map::{Dimension, Feature, Region, World};
    let mut layers = axlauncher_core::desktop::seed_map::Layers::default();
    for feature in [Feature::Village, Feature::Stronghold, Feature::Spawn] {
        layers.set(feature, true);
    }
    let world = World::new("10292992", "1.21.3", Dimension::Overworld, 64)
        .unwrap()
        .with_layers(layers)
        .with_terrain(true, true);
    let region = Region {
        x: -2048,
        z: -2048,
        scale: 16,
        preview: false,
    };
    let villages = run(renderer.render(data, world, region)).unwrap();
    assert_eq!(
        villages.markers,
        run(renderer.markers(data, world, region)).unwrap()
    );
    assert!(villages.markers.iter().any(|p| p.kind == Feature::Village));
    assert!(villages.markers.iter().any(|p| p.kind == Feature::Spawn));
    let stronghold = *villages
        .markers
        .iter()
        .find(|p| p.kind == Feature::Stronghold)
        .unwrap();
    let layout = run(renderer.structure(data, world, stronghold)).unwrap();
    assert!(layout.parts.iter().any(|part| part.portal));
    for marker in villages.markers {
        let [x, z] = marker.at;
        assert!((-2048..2048).contains(&x) && (-2048..2048).contains(&z));
    }
    let mut layers = axlauncher_core::desktop::seed_map::Layers::default();
    layers.set(Feature::NetherFossil, true);
    let nether = World::new("10292992", "26.3", Dimension::Nether, 64)
        .unwrap()
        .with_layers(layers);
    let region = Region {
        x: -512,
        z: -512,
        scale: 4,
        preview: false,
    };
    let fossils = run(renderer.render(data, nether, region)).unwrap();
    assert_eq!(fossils.markers.len(), 158);
    let layout = run(renderer.structure(data, nether, fossils.markers[0])).unwrap();
    assert!(!layout.blocks.is_empty());
}

fn assert_city_models(
    renderer: &axlauncher_core::desktop::seed_map::Renderer,
    data: &axlauncher_core::desktop::data::DataRoot,
) {
    use axlauncher_core::desktop::seed_map::{Dimension, Feature, Region, World};
    let region = Region {
        x: 0,
        z: 0,
        scale: 16,
        preview: false,
    };
    for (dim, kind) in [
        (Dimension::Overworld, Feature::AncientCity),
        (Dimension::End, Feature::EndCity),
    ] {
        let mut layers = axlauncher_core::desktop::seed_map::Layers::default();
        layers.set(kind, true);
        let world = World::new("10292992", "26.3", dim, 128)
            .unwrap()
            .with_layers(layers);
        let tile = run(renderer.render(data, world, region)).unwrap();
        let marker = *tile.markers.first().expect("city in positive quadrant");
        let layout = run(renderer.structure(data, world, marker)).unwrap();
        assert!(layout.parts.len() > 1, "{kind:?}");
        assert!(layout.blocks.len() > 100, "{kind:?}");
        for block in &layout.blocks {
            let part = &layout.parts[block.part];
            assert!((0..3).all(|i| (part.min[i]..=part.max[i]).contains(&block.at[i])));
        }
        assert_container_loot(renderer, data, world, marker, &layout);
    }
}

/// Both city kinds list chests whose predicted loot holds items.
fn assert_container_loot(
    renderer: &axlauncher_core::desktop::seed_map::Renderer,
    data: &axlauncher_core::desktop::data::DataRoot,
    world: axlauncher_core::desktop::seed_map::World,
    marker: axlauncher_core::desktop::seed_map::Marker,
    layout: &axlauncher_core::desktop::seed_map::Layout,
) {
    let insight = &layout.insight;
    let quick = run(renderer.insight(data, world, marker)).unwrap();
    assert_eq!(&quick, insight, "{marker:?}");
    assert!(
        insight.supported && insight.capabilities.containers,
        "{marker:?}"
    );
    let chest = insight
        .containers()
        .find(|chest| chest.table.is_some())
        .expect("a chest with a loot table");
    let loot = run(renderer.loot(data, world, marker, chest)).unwrap();
    assert!(
        loot.supported && !loot.items.is_empty(),
        "{marker:?}: {loot:?}"
    );
}

fn assert_profiles(
    renderer: &axlauncher_core::desktop::seed_map::Renderer,
    data: &axlauncher_core::desktop::data::DataRoot,
) {
    use axlauncher_core::desktop::seed_map::Feature;
    let modern = run(renderer.profile(data, "1.21.3")).unwrap();
    assert_eq!(modern.underground, [7, 3, 0]);
    assert_ne!(modern.features[0] & Feature::Village as u32, 0);
    assert_ne!(modern.features[1] & Feature::Fortress as u32, 0);
    assert!(modern.biomes.contains(&185) && modern.ores.contains(&0));
    let legacy = run(renderer.profile(data, "1.12.2")).unwrap();
    assert!(!legacy.biomes.contains(&185) && legacy.ores.is_empty());
    for (version, expected) in [("1.13.2", [0; 3]), ("1.14", [7, 3, 0])] {
        let profile = run(renderer.profile(data, version)).unwrap();
        assert_eq!(profile.underground, expected, "{version}");
    }
}

/// A modern Overworld chunk has caves, deepslate and ore candidates.
fn assert_underground(
    renderer: &axlauncher_core::desktop::seed_map::Renderer,
    data: &axlauncher_core::desktop::data::DataRoot,
) {
    use axlauncher_core::desktop::seed_map::{Dimension, World, underground};
    let world = World::new("10292992", "1.21.3", Dimension::Overworld, 64).unwrap();
    let volume = run(renderer.underground_chunk(data, world, [0, 0])).unwrap();
    assert_eq!(volume.height, 384);
    assert_eq!(volume.origin, [-1, -64, -1]);
    let count = |test: fn(u8) -> bool| volume.blocks.iter().filter(|block| test(**block)).count();
    assert!(count(|block| block == underground::AIR) > 1000);
    assert!(count(|block| block == underground::DEEPSLATE) > 1000);
    assert!(count(|block| block >= underground::ORE_BASE) > 10);
}
