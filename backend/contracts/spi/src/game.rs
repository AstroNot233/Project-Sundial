// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, atomic::AtomicBool};

/// Supervises a prepared game until its classified exit.
pub trait Launcher {
    fn launch(&self, launch: GameLaunch<'_>) -> impl Future<Output = Result<GameRun, LaunchError>>;
}

pub struct GameLaunch<'a> {
    pub command: LaunchCommand,
    pub console_secret: Option<&'a str>,
    pub observer: Arc<GameObserver>,
    pub stop: StopSignal,
}

impl GameLaunch<'_> {
    pub fn new(command: LaunchCommand) -> Self {
        Self {
            command,
            console_secret: None,
            observer: Arc::new(|_| {}),
            stop: StopSignal::default(),
        }
    }
}

/// Receives lifecycle notifications from the supervising process.
pub type GameObserver = dyn Fn(GameSignal) + Send + Sync;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameSignal {
    Spawned(u32),
    Ready,
    WindowShown,
    SlowStart,
}

/// Shared stop intent survives the asynchronous launch handoff.
pub type StopSignal = Arc<AtomicBool>;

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
    pub crash_report: Option<String>,
    pub jvm_fatal_error: Option<String>,
    pub latest_log: Option<String>,
    pub debug_log: Option<String>,
    pub started: std::time::SystemTime,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
    /// The directory the game's working files are resolved against.
    pub working_directory: PathBuf,
    /// Variables added to, or removed from, the inherited environment. A `None`
    /// value removes the name.
    pub environment: Vec<(String, Option<String>)>,
}

impl std::fmt::Debug for LaunchCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchCommand")
            .field("program", &self.program)
            .field("argument_count", &self.args.len())
            .field("working_directory", &self.working_directory)
            .finish_non_exhaustive()
    }
}

/// Why a launch did not reach a successful exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchError {
    /// The user canceled before the game process was created.
    Canceled,
    /// The program could not be started, with the reason the platform gave.
    NotFound(String),
    /// The process ran, but its console output could not be fully captured.
    ConsoleOutput(String),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Canceled => formatter.write_str("launch canceled before starting the game"),
            Self::NotFound(reason) => write!(formatter, "cannot start the program: {reason}"),
            Self::ConsoleOutput(reason) => {
                write!(formatter, "could not capture console output: {reason}")
            }
        }
    }
}

impl std::error::Error for LaunchError {}
