//! Host ownership of the game lock and the installation's relayed writers.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use axlauncher_storage::{DataDir, DataPath};
use tokio::task::JoinSet;

use crate::downloads::Downloads;
use crate::{Cancellation, Event, Request};
use axlauncher_observability::TraceContext;

use crate::installation::{Command, JavaPaths, Reply, Update};

type TransferResult = (u64, Result<(), axlauncher_download_spi::DownloadFailure>);

mod runtimes;
mod workers;
use runtimes::RuntimeHolds;
pub use runtimes::lock_runtime;
pub(crate) use workers::{InstallShutdown, close, configure};

/// Runs one install in a new worker and keeps the game lock through both drains.
pub async fn install(
    data: &DataDir,
    command: Command,
    downloads: Downloads,
    cancel: Cancellation,
    register: impl FnMut(PathBuf, u32) -> Result<JavaPaths, String>,
    report: impl FnMut(Update),
) -> Result<String, String> {
    install_traced(
        None,
        data,
        command,
        |_| Ok(downloads.clone()),
        cancel,
        register,
        report,
    )
    .await
}

/// Runs one install with a caller-provided correlation identity.
pub async fn install_traced(
    trace: Option<TraceContext>,
    data: &DataDir,
    mut command: Command,
    route: impl FnMut(&crate::downloads::File) -> Result<Downloads, String>,
    cancel: Cancellation,
    register: impl FnMut(PathBuf, u32) -> Result<JavaPaths, String>,
    report: impl FnMut(Update),
) -> Result<String, String> {
    if !command.uses_data(data) {
        return Err("The installation request does not match the host's game layout.".into());
    }
    let lock = command.lock(data)?;
    let worker = workers::start(Arc::clone(&lock))?;
    let mut relays = Relays {
        route,
        runtimes: RuntimeHolds::new(
            std::path::absolute(data.path(DataPath::JavaVersions))
                .map_err(|error| error.to_string())?,
        ),
        lease: None,
        lock,
        cancel: Cancellation::default(),
        tasks: JoinSet::new(),
    };
    let mut relay = InstallReplies::new(register, report);
    let result = match worker.request_traced(data, &command, trace) {
        Ok(mut request) => {
            relay
                .receive(&mut request, &command, cancel, &mut relays)
                .await
        }
        Err(error) => Err(error),
    };
    worker.close();
    relays.drain().await;
    let cleanup = worker
        .finish()
        .map_err(|error| format!("Could not clean up the installation worker: {error}"));
    result.and_then(|version| cleanup.map(|()| version))
}

struct Relays<Route> {
    route: Route,
    runtimes: RuntimeHolds,
    lease: Option<crate::downloads::DownloadLease>,
    lock: Arc<[File]>,
    cancel: Cancellation,
    tasks: JoinSet<TransferResult>,
}

struct InstallReplies<Register, Report> {
    register: Register,
    report: Report,
    resolved: Option<String>,
}

impl<Register, Report> InstallReplies<Register, Report> {
    fn new(register: Register, report: Report) -> Self {
        Self {
            register,
            report,
            resolved: None,
        }
    }
}

impl<Register, Report> InstallReplies<Register, Report>
where
    Register: FnMut(PathBuf, u32) -> Result<JavaPaths, String>,
    Report: FnMut(Update),
{
    fn accept(
        &mut self,
        reply: Reply,
        request: &Request<Reply>,
        command: &Command,
        relays: &mut Relays<impl FnMut(&crate::downloads::File) -> Result<Downloads, String>>,
    ) -> Result<(), String> {
        if self.resolved.is_some() {
            return Err("Invalid installation worker reply.".into());
        }
        let update = match reply {
            Reply::Progress(progress) => Update::Progress(progress),
            Reply::RetryingAfterJava => Update::RetryingAfterJava,
            Reply::Cancelled => Update::Cancelled,
            Reply::Download { callback, file } => return relays.download(request, callback, file),
            Reply::HoldRuntime {
                callback,
                directory,
            } => return relays.runtimes.acquire(request, callback, directory.into()),
            Reply::ReleaseRuntime { directory } => {
                return relays.runtimes.release(&PathBuf::from(directory));
            }
            Reply::RegisterJava {
                callback,
                major,
                executable,
            } => {
                return request.respond(callback, (self.register)(executable.into(), major));
            }
            Reply::Resolved(version) if command.accepts(&version) => {
                self.resolved = Some(version);
                return Ok(());
            }
            Reply::Resolved(_) => return Err("Invalid installation worker reply.".into()),
        };
        (self.report)(update);
        Ok(())
    }
    async fn receive(
        &mut self,
        request: &mut Request<Reply>,
        command: &Command,
        cancel: Cancellation,
        relays: &mut Relays<impl FnMut(&crate::downloads::File) -> Result<Downloads, String>>,
    ) -> Result<String, String> {
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    (self.report)(Update::Cancelled);
                    return Err("Installation cancelled.".into());
                }
                held = relays.runtimes.next(), if relays.runtimes.waiting() => relays.runtimes.respond(request, held?)?,
                transfer = relays.tasks.join_next(), if !relays.tasks.is_empty() => {
                    let (callback, result) = transfer.expect("active relay").map_err(|error| error.to_string())?;
                    request.respond(callback, result)?;
                }
                event = request.next() => match event {
                    Some(Event::Reply(frame)) => self.accept(frame, request, command, relays)?,
                    Some(Event::Finished(result)) => {
                        result?;
                        if !relays.tasks.is_empty() {
                            return Err("Installation finished with downloads still pending.".into());
                        }
                        return self.resolved.take().ok_or_else(|| "Installation did not return a resolved version.".into());
                    }
                    Some(Event::Disconnected) | None => return Err("Installation worker exited without finishing.".into()),
                }
            }
        }
    }
}

impl<Route: FnMut(&crate::downloads::File) -> Result<Downloads, String>> Relays<Route> {
    fn download(
        &mut self,
        request: &Request<Reply>,
        callback: u64,
        file: crate::downloads::File,
    ) -> Result<(), String> {
        let guard = match self.runtimes.guard(file.destination(), &self.lock) {
            Ok(guard) => guard,
            Err(error) => {
                return request.respond(
                    callback,
                    Err::<(), axlauncher_download_spi::DownloadFailure>(error.into()),
                );
            }
        };
        let downloads = (self.route)(&file)?;
        self.lease.get_or_insert_with(|| downloads.hold());
        let (transfer, progress) = match downloads.start_guarded(file, guard) {
            Ok(transfer) => transfer,
            Err(error) => {
                return request.respond(
                    callback,
                    Err::<(), axlauncher_download_spi::DownloadFailure>(error.into()),
                );
            }
        };
        let cancel = self.cancel.clone();
        self.tasks.spawn(async move {
            (
                callback,
                Downloads::finish_guarded(transfer, cancel, progress).await,
            )
        });
        Ok(())
    }

    async fn drain(&mut self) {
        self.cancel.cancel();
        while self.tasks.join_next().await.is_some() {}
    }
}
