// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_mod_metadata::ModManifest;
use axlauncher_spi::game::ConsoleRecord;
use axlauncher_spi::game::{ExitStatusFacts, GameTermination};
use serde::{Deserialize, Serialize};

pub struct AnalysisInput<'a> {
    pub exit: ExitStatusFacts,
    pub termination: GameTermination,
    pub ready: bool,
    pub console: &'a [ConsoleRecord],
    pub report: Option<&'a str>,
    pub hs_err: Option<&'a str>,
    pub latest: Option<&'a str>,
    pub debug: Option<&'a str>,
    pub mods: &'a [ModManifest],
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Analysis {
    pub primary: Option<Finding>,
    pub secondary: Vec<Finding>,
    pub unrecognized: Option<Unrecognized>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub id: &'static str,
    pub confidence: Confidence,
    pub captures: Vec<(String, String)>,
    pub mods: Vec<String>,
    pub actions: Vec<String>,
    pub evidence: Vec<Evidence>,
    pub title_key: &'static str,
    pub body_key: &'static str,
}
#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub enum SourceKind {
    TerminalException,
    ExceptionChain,
    ReportDetails,
    LogEventError,
    HsErrFrame,
    JvmInitialization,
    JvmStderr,
    Exit,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Evidence {
    pub source: SourceKind,
    pub line: usize,
    pub text: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Unrecognized {
    pub terminal_exception: Option<String>,
    pub suspected_mods: Vec<String>,
}
