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
