// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_crash_analysis::{Analysis, Redactor};
use axlauncher_event::EventScope;
use axlauncher_launch::plan::Session;
use axlauncher_spi::GameRun;
use axlauncher_spi::LaunchCommand;
use axlauncher_storage::GameDir;
use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

mod build;
pub(super) mod export;
pub use export::export;

pub const EXPORT_FILENAME: &str = "axolotl-diagnostics.zip";

pub struct RunReport {
    analysis: Analysis,
    run: GameRun,
    version: String,
    entries: Vec<axlauncher_launch::artifacts::BundleEntry>,
    redactor: Redactor,
    notices: Vec<String>,
}

impl RunReport {
    pub fn analysis(&self) -> &Analysis {
        &self.analysis
    }
    pub(super) fn share_version(&self) -> String {
        self.redactor.redact(&self.version).0
    }
    pub fn notices(&self) -> &[String] {
        &self.notices
    }
    pub fn is_startup_failure(&self) -> bool {
        matches!(
            self.run.termination,
            axlauncher_spi::GameTermination::StartupFailed(_)
        )
    }
    pub fn termination(&self) -> axlauncher_spi::GameTermination {
        self.run.termination
    }
    pub fn console_log(&self) -> &Path {
        &self.run.console_log
    }
}

type Reports = VecDeque<(EventScope, Arc<RunReport>)>;
fn reports() -> &'static Mutex<Reports> {
    static REPORTS: OnceLock<Mutex<Reports>> = OnceLock::new();
    REPORTS.get_or_init(Mutex::default)
}

pub fn report(scope: EventScope) -> Option<Arc<RunReport>> {
    reports()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(key, _)| *key == scope)
        .map(|(_, report)| Arc::clone(report))
}

pub(super) fn record(
    scope: EventScope,
    version: &str,
    game: &GameDir,
    command: &LaunchCommand,
    run: &GameRun,
    session: &Session,
) -> Result<bool, String> {
    if run.artifacts.is_none() {
        return Ok(false);
    }
    let report = Arc::new(build::build(version, game, command, run, session)?);
    let mut reports = reports()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    reports.retain(|(previous, _)| *previous != scope);
    reports.push_back((scope, report));
    while reports.len() > 8 {
        reports.pop_front();
    }
    Ok(true)
}
