// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Running a prepared command without blocking the caller's thread.
//!
//! Waiting for a child process is blocking work. Doing it inside an async task
//! would stall whatever drives that task — a UI event loop among them — for as
//! long as the game runs. The wait therefore happens on its own thread, which
//! reports back through a channel; the future polls that channel and parks the
//! waiting thread until the sender wakes it.
//!
//! No runtime is involved: a oneshot channel carries one result, and the wake
//! it performs on send is the only thing the future needs.

use std::future::Future;
use std::io::{self, BufWriter};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex, atomic::Ordering, mpsc};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use axlauncher_spi::game::{ExitStatusFacts, GameLaunch, GameObserver, GameRun, StopSignal};
use axlauncher_spi::game::{LaunchCommand, LaunchError};
use axlauncher_storage::sanitize_child_environment;

use crate::platform;

mod console;
mod exit;
mod lines;
mod markers;
mod supervise;
mod tree;

/// Supervises a game on a dedicated thread and wakes its asynchronous caller.
pub(crate) fn run(launch: GameLaunch<'_>) -> impl Future<Output = Result<GameRun, LaunchError>> {
    let slot = Arc::new(Slot::default());
    let token = launch.console_secret.map(str::to_owned);
    let command = launch.command;
    let observer = launch.observer;
    let stop = launch.stop;
    std::thread::spawn({
        let slot = Arc::clone(&slot);
        move || slot.complete(wait(&command, token.as_deref(), observer, stop))
    });
    Awaiting { slot }
}

fn wait(
    command: &LaunchCommand,
    token: Option<&str>,
    observer: Arc<GameObserver>,
    stop: StopSignal,
) -> Result<GameRun, LaunchError> {
    check_stop(&stop)?;
    let mut log = axlauncher_storage::open_instance_console_log(&command.working_directory)
        .map_err(|error| {
            LaunchError::NotFound(format!("cannot open the instance console log: {error}"))
        })?;
    let mut tree = tree::Tree::new().map_err(console_error)?;
    let artifacts = crate::artifacts::ArtifactReader::open(&command.working_directory)
        .inspect_err(|error| tracing::warn!(%error, "Could not pin the game diagnostic directory"))
        .ok();
    let started = std::time::SystemTime::now();
    let mut prepared = build(command);
    prepared.stdout(Stdio::piped()).stderr(Stdio::piped());
    check_stop(&stop)?;
    let mut child = prepared
        .spawn()
        .map_err(|error| LaunchError::NotFound(error.to_string()))?;
    log.disable_cleanup(true);
    if let Err(error) = tree.attach(&child) {
        tracing::warn!(%error, "game tree assignment failed");
    }
    observer(axlauncher_spi::game::GameSignal::Spawned(child.id()));
    let facts = Arc::new(Mutex::new(exit::ExitFacts::default()));
    let status = capture(
        &mut child,
        log.as_file_mut(),
        token,
        &tree,
        &facts,
        observer,
        &stop,
    )?;
    let mut facts = facts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    #[cfg(unix)]
    let signal = {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    };
    #[cfg(windows)]
    let signal = None;
    let status = ExitStatusFacts {
        code: status.code(),
        signal,
    };
    Ok(facts.finish(status, artifacts.as_ref(), child.id(), started, log.path()))
}

fn check_stop(stop: &StopSignal) -> Result<(), LaunchError> {
    if stop.load(Ordering::Acquire) {
        return Err(LaunchError::Canceled);
    }
    Ok(())
}

fn capture(
    child: &mut std::process::Child,
    log: &mut std::fs::File,
    token: Option<&str>,
    tree: &tree::Tree,
    facts: &Arc<Mutex<exit::ExitFacts>>,
    observer: Arc<GameObserver>,
    stop: &StopSignal,
) -> Result<std::process::ExitStatus, LaunchError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| console_error(io::Error::other("missing stdout pipe")))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| console_error(io::Error::other("missing stderr pipe")))?;
    let sink = Arc::new(Mutex::new(BufWriter::new(
        log.try_clone().map_err(console_error)?,
    )));
    let (completed, readers) = mpsc::channel();
    spawn_reader(
        stdout,
        Arc::clone(&sink),
        token,
        completed.clone(),
        console::Tee::new(
            Arc::clone(facts),
            Arc::clone(&observer),
            axlauncher_spi::game::Stream::Stdout,
        ),
    );
    spawn_reader(
        stderr,
        sink,
        token,
        completed,
        console::Tee::new(
            Arc::clone(facts),
            Arc::clone(&observer),
            axlauncher_spi::game::Stream::Stderr,
        ),
    );
    let mut supervisor = supervise::Supervisor::new();
    let status = loop {
        if let Some(status) = tree
            .poll_exit(child, supervisor.is_stopping())
            .map_err(console_error)?
        {
            break status;
        }
        if let Err(error) = supervisor.tick(tree, child, facts, observer.as_ref(), stop) {
            tracing::warn!(%error, "game supervision operation failed");
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    drain_readers(readers)?;
    Ok(status)
}

fn drain_readers(readers: mpsc::Receiver<io::Result<()>>) -> Result<(), LaunchError> {
    let deadline = Instant::now() + Duration::from_secs(2);
    for _ in 0..2 {
        match readers.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(result) => result.map_err(console_error)?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                tracing::warn!("game console pipes remained open after process exit");
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(console_error(io::Error::other(
                    "console reader ended without reporting",
                )));
            }
        }
    }
    Ok(())
}

fn spawn_reader(
    stream: impl io::Read + Send + 'static,
    sink: Arc<Mutex<BufWriter<std::fs::File>>>,
    token: Option<&str>,
    completed: mpsc::Sender<io::Result<()>>,
    tee: console::Tee,
) {
    let token = token.map(str::to_owned);
    std::thread::spawn(move || {
        let result = console::copy(stream, sink.as_ref(), token.as_deref(), Some(tee));
        if let Err(error) = completed.send(result) {
            tracing::debug!(%error, "game console completion receiver closed");
        }
    });
}
fn console_error(error: io::Error) -> LaunchError {
    LaunchError::ConsoleOutput(error.to_string())
}

/// The child command a `LaunchCommand` describes.
pub(crate) fn build(command: &LaunchCommand) -> std::process::Command {
    let mut child = std::process::Command::new(&command.program);
    child
        .args(&command.args)
        .current_dir(&command.working_directory);
    for (name, value) in &command.environment {
        match value {
            Some(value) => {
                child.env(name, value);
            }
            None => {
                child.env_remove(name);
            }
        }
    }
    sanitize_child_environment(&mut child);
    platform::hide_console(&mut child);
    child
}

/// The single result the worker thread hands back.
///
/// `waker` is set by the first poll and taken by the worker: whichever of the
/// two happens second wakes the other, and neither can miss the other.
#[derive(Default)]
struct Slot {
    state: Mutex<SlotState>,
}

#[derive(Default)]
struct SlotState {
    outcome: Option<Result<GameRun, LaunchError>>,
    waker: Option<Waker>,
}

impl Slot {
    /// Stores `outcome` and wakes a waiting task, if any.
    fn complete(&self, outcome: Result<GameRun, LaunchError>) {
        let waker = {
            let mut state = self.state.lock().expect("slot state");
            state.outcome = Some(outcome);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Takes the outcome, or registers `waker` for the completion.
    fn poll(&self, waker: &Waker) -> Poll<Result<GameRun, LaunchError>> {
        let mut state = self.state.lock().expect("slot state");
        if let Some(outcome) = state.outcome.take() {
            return Poll::Ready(outcome);
        }
        state.waker = Some(waker.clone());
        Poll::Pending
    }
}

struct Awaiting {
    slot: Arc<Slot>,
}

impl Future for Awaiting {
    type Output = Result<GameRun, LaunchError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        self.slot.poll(context.waker())
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/launch/src/process.rs"]
mod tests;
#[cfg(test)]
pub(crate) use tests::current_thread_waker;
