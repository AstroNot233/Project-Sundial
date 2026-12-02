// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::path::{Path, PathBuf};

use axlauncher_download_engine::Direct;
use axlauncher_install::prepare::Progress;
use axlauncher_launch::Target;
use axlauncher_network_spi::{DownloadMirror, FetchError, Network};
use axlauncher_spi::{
    Java, JavaMode, LoaderError, LoaderKind, LoaderProfile, LoaderRequest, LoaderResolution,
    LoaderVersion, ModLoader,
};

use super::super::InstallRequest;
use super::*;

const URL: &str = "https://maven.example/installer.jar";
const PATH: &str = "example/installer.jar";
const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const GAME: &str = "1.20.1";

struct TestNetwork {
    calls: RefCell<Vec<String>>,
    installer: Result<Vec<u8>, FetchError>,
}

impl Network for TestNetwork {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.calls.borrow_mut().push(url.into());
        if url == URL {
            return self.installer.clone();
        }
        Err(FetchError::Fatal("no vanilla manifest".into()))
    }
}

#[derive(Default)]
struct InstallerLoader {
    calls: Cell<usize>,
    bytes: RefCell<Vec<Vec<u8>>>,
}

impl ModLoader for InstallerLoader {
    fn kind(&self) -> LoaderKind {
        LoaderKind::Forge
    }

    async fn versions(&self, _: &str) -> Result<Vec<LoaderVersion>, LoaderError> {
        unreachable!()
    }

    async fn resolve(&self, _: LoaderRequest) -> Result<LoaderResolution, LoaderError> {
        self.calls.set(self.calls.get() + 1);
        Err(LoaderError::Unsupported {
            loader: self.kind(),
        })
    }

    fn installer_profile(
        &self,
        installer: &[u8],
        game: &str,
    ) -> Result<LoaderProfile, LoaderError> {
        assert_eq!(game, GAME);
        self.bytes.borrow_mut().push(installer.to_vec());
        Ok(LoaderProfile {
            installer_recipe: None,
            version_id: GAME.into(),
            document: Vec::new(),
            files: Vec::new(),
        })
    }
}

impl Java for InstallerLoader {
    fn executable(&self, _: JavaMode) -> Option<PathBuf> {
        None
    }
    fn executable_for(&self, _: u32, _: JavaMode) -> Option<PathBuf> {
        None
    }

    fn executable_at(&self, _: &Path, _: Option<u32>, _: JavaMode) -> Option<PathBuf> {
        None
    }
}

fn run<T>(task: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(task)
}

fn setup(path: &str) -> LoaderInstaller {
    LoaderInstaller {
        url: URL.into(),
        sha1: Some(SHA1.into()),
        path: path.into(),
    }
}

#[test]
fn downloads_verifies_and_reuses_the_installer_bytes() {
    let root = tempfile::tempdir().unwrap();
    let game_root = GameDir::new(root.path(), GameLayout::Axolotl);
    let network = TestNetwork {
        calls: RefCell::default(),
        installer: Ok(b"abc".to_vec()),
    };
    let loader = InstallerLoader::default();
    let downloader = Direct(&network);
    let target = Target::host();
    let request = install_request(&network, &downloader, &loader, &game_root, &target, GAME);
    let destination = GameDir::new(root.path(), GameLayout::Axolotl)
        .libraries()
        .join(PATH);
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, b"old").unwrap();
    for _ in 0..2 {
        run(request.profile(LoaderResolution::Installer {
            primary: setup(PATH),
            alternate: None,
        }))
        .unwrap();
    }
    assert_eq!(*network.calls.borrow(), [URL]);
    assert_eq!(*loader.bytes.borrow(), [b"abc".to_vec(), b"abc".to_vec()]);
    assert_eq!(std::fs::read(destination).unwrap(), b"abc");
}

#[test]
fn an_unsafe_path_is_refused_before_a_download() {
    let root = tempfile::tempdir().unwrap();
    let network = TestNetwork {
        calls: RefCell::default(),
        installer: Ok(Vec::new()),
    };
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let error = run(download(
        &Direct(&network),
        &game,
        &setup("../installer.jar"),
        None,
    ))
    .unwrap_err();
    assert!(matches!(
        error,
        LoaderInstallError::Place(PlaceError::InvalidPath { .. })
    ));
    assert!(network.calls.borrow().is_empty());
}

#[test]
fn a_failed_download_is_reported_as_an_installer_error() {
    let root = tempfile::tempdir().unwrap();
    let network = TestNetwork {
        calls: RefCell::default(),
        installer: Err(FetchError::Fatal("no installer".into())),
    };
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let error = run(download(&Direct(&network), &game, &setup(PATH), None)).unwrap_err();
    assert!(
        matches!(error, LoaderInstallError::Installer(reason) if reason.contains("no installer"))
    );
    assert!(
        !GameDir::new(root.path(), GameLayout::Axolotl)
            .libraries()
            .join(PATH)
            .exists()
    );
}

#[test]
fn vanilla_errors_win_over_loader_errors() {
    assert_vanilla_failure(GAME, 1, &[Progress::Version]);
}

#[test]
fn invalid_game_versions_do_not_reach_the_provider() {
    assert_vanilla_failure("../invalid", 0, &[]);
}

fn assert_vanilla_failure(id: &str, calls: usize, expected: &[Progress]) {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let loader = InstallerLoader::default();
    let network = TestNetwork {
        calls: RefCell::default(),
        installer: Ok(Vec::new()),
    };
    let downloader = Direct(&network);
    let target = Target::host();
    let request = install_request(&network, &downloader, &loader, &game, &target, id);
    let mut reports = Vec::new();
    let error = run(request.install(|stage| reports.push(stage))).unwrap_err();
    assert!(matches!(error, LoaderInstallError::Vanilla(_)));
    assert_eq!(loader.calls.get(), calls);
    assert_eq!(reports, expected);
}

fn install_request<'a>(
    network: &'a TestNetwork,
    downloader: &'a Direct<'a, TestNetwork>,
    loader: &'a InstallerLoader,
    game_root: &'a GameDir,
    target: &'a Target,
    id: &str,
) -> InstallRequest<'a, TestNetwork, Direct<'a, TestNetwork>, InstallerLoader, InstallerLoader> {
    InstallRequest {
        network,
        downloader,
        loader,
        java: loader,
        game_root,
        request: LoaderRequest {
            game_version: id.into(),
            loader_version: None,
        },
        target,
        concurrency: 1,
    }
}

const ALTERNATE_URL: &str = "https://maven.example/historical-installer.jar";
const ALTERNATE_PATH: &str = "example/historical-installer.jar";
const MIRROR_URL: &str = "https://mirror.example/installer.jar";

struct HistoricalNetwork {
    primary: Result<Vec<u8>, FetchError>,
    mirror: Option<Result<Vec<u8>, FetchError>>,
    calls: RefCell<Vec<String>>,
}

impl Network for HistoricalNetwork {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.calls.borrow_mut().push(url.into());
        match url {
            URL => self.primary.clone(),
            MIRROR_URL => self.mirror.clone().expect("configured mirror"),
            ALTERNATE_URL => Ok(b"abc".to_vec()),
            _ => panic!("unexpected installer URL: {url}"),
        }
    }

    fn download_mirror(&self, url: &str, _: bool) -> Option<DownloadMirror> {
        (url == URL && self.mirror.is_some()).then(|| DownloadMirror {
            url: MIRROR_URL.into(),
            preferred: false,
        })
    }
}

#[test]
fn a_historical_installer_uses_its_own_path_when_the_primary_returns_404() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let network = missing_primary(None);
    let mut primary = setup(PATH);
    primary.sha1 = None;
    let alternate = LoaderInstaller {
        url: ALTERNATE_URL.into(),
        sha1: None,
        path: ALTERNATE_PATH.into(),
    };
    let bytes = run(download(
        &Direct(&network),
        &game,
        &primary,
        Some(&alternate),
    ))
    .unwrap();
    assert_eq!(*network.calls.borrow(), [URL, ALTERNATE_URL]);
    assert_eq!(bytes, b"abc");
    assert!(!game.libraries().join(PATH).exists());
    assert!(game.libraries().join(ALTERNATE_PATH).is_file());
}

#[test]
fn a_mirror_timeout_preserves_the_primary_404_and_reaches_the_historical_installer() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let network = missing_primary(Some(Err(FetchError::Retryable("timeout".into()))));
    let mut primary = setup(PATH);
    primary.sha1 = None;
    let alternate = LoaderInstaller {
        url: ALTERNATE_URL.into(),
        sha1: None,
        path: ALTERNATE_PATH.into(),
    };

    let bytes = run(download(
        &Direct(&network),
        &game,
        &primary,
        Some(&alternate),
    ))
    .unwrap();
    let calls = network.calls.into_inner();
    assert_eq!(calls.first().map(String::as_str), Some(URL));
    assert!(
        calls[1..calls.len() - 1]
            .iter()
            .all(|url| url == MIRROR_URL)
    );
    assert!(calls.len() > 2);
    assert_eq!(calls.last().map(String::as_str), Some(ALTERNATE_URL));
    assert_eq!(bytes, b"abc");
}

#[test]
fn a_mirror_checksum_mismatch_takes_precedence_over_the_primary_404() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let network = missing_primary(Some(Ok(b"bad".to_vec())));
    let alternate = LoaderInstaller {
        url: ALTERNATE_URL.into(),
        sha1: Some(SHA1.into()),
        path: ALTERNATE_PATH.into(),
    };
    let error = run(download(
        &Direct(&network),
        &game,
        &setup(PATH),
        Some(&alternate),
    ))
    .unwrap_err();
    assert!(
        matches!(error, LoaderInstallError::Installer(reason) if reason.contains("SHA-1 mismatch"))
    );
    assert!(
        !network
            .calls
            .borrow()
            .iter()
            .any(|url| url == ALTERNATE_URL)
    );
}

fn missing_primary(mirror: Option<Result<Vec<u8>, FetchError>>) -> HistoricalNetwork {
    HistoricalNetwork {
        primary: Err(FetchError::Rejected {
            status: 404,
            body: Vec::new(),
        }),
        mirror,
        calls: RefCell::default(),
    }
}

#[test]
fn a_bad_primary_checksum_does_not_try_the_historical_installer() {
    let root = tempfile::tempdir().unwrap();
    let game = GameDir::new(root.path(), GameLayout::Axolotl);
    let network = HistoricalNetwork {
        primary: Ok(b"bad".to_vec()),
        mirror: None,
        calls: RefCell::default(),
    };
    let alternate = LoaderInstaller {
        url: ALTERNATE_URL.into(),
        sha1: Some(SHA1.into()),
        path: ALTERNATE_PATH.into(),
    };
    let error = run(download(
        &Direct(&network),
        &game,
        &setup(PATH),
        Some(&alternate),
    ))
    .unwrap_err();
    assert!(
        matches!(error, LoaderInstallError::Installer(reason) if reason.contains("SHA-1 mismatch"))
    );
    assert!(!network.calls.borrow().contains(&ALTERNATE_URL.to_owned()));
    assert!(!game.libraries().join(ALTERNATE_PATH).exists());
}
