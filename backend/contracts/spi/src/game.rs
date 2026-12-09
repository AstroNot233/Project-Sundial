// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::Future;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{LaunchCommand, LaunchError};

/// Supervises a prepared game until its classified exit.
pub trait Launcher {
    fn launch(&self, launch: GameLaunch<'_>) -> impl Future<Output = Result<GameRun, LaunchError>>;
}

pub struct GameLaunch<'a> {
    pub command: LaunchCommand,
    pub console_secret: Option<&'a str>,
    pub observer: Arc<dyn GameObserver>,
    pub stop: StopSignal,
}

impl GameLaunch<'_> {
    pub fn new(command: LaunchCommand) -> Self {
        Self {
            command,
            console_secret: None,
            observer: Arc::new(Silent),
            stop: StopSignal::default(),
        }
    }
}

struct Silent;
impl GameObserver for Silent {
    fn spawned(&self, _pid: u32) {}
    fn signal(&self, _signal: GameSignal) {}
}

pub trait GameObserver: Send + Sync {
    fn spawned(&self, pid: u32);
    fn signal(&self, signal: GameSignal);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameSignal {
    Ready,
    WindowShown,
    SlowStart,
}

/// Shared stop intent survives the asynchronous launch handoff.
#[derive(Debug, Clone, Default)]
pub struct StopSignal(Arc<AtomicBool>);

impl StopSignal {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameTermination {
    Exited,
    Stopped,
    StartupFailed(StartupFailure),
    Crashed(CrashKind),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupFailure {
    SpawnFailed,
    JvmInit,
    CrashedDuringInit,
    ExitedBeforeReady,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashKind {
    Report,
    ReportUnsaved,
    Native,
    AbnormalExit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExitStatusFacts {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRun {
    pub termination: GameTermination,
    pub exit: ExitStatusFacts,
    pub ready: bool,
    pub console_log: PathBuf,
    pub artifacts: Option<RunArtifacts>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRecord {
    pub stream: Stream,
    pub level: Option<String>,
    pub logger: Option<String>,
    pub thread: Option<String>,
    pub text: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunArtifacts {
    pub console: Vec<ConsoleRecord>,
    pub crash_report: Option<PathBuf>,
    pub jvm_fatal_error: Option<PathBuf>,
    pub latest_log: Option<PathBuf>,
    pub debug_log: Option<PathBuf>,
    pub console_log: PathBuf,
    pub pid: u32,
    pub started: std::time::SystemTime,
}
