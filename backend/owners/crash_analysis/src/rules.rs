// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::SourceKind;
use regex::Regex;
use serde::Deserialize;
use std::sync::OnceLock;

use crate::input::Confidence;

#[derive(Deserialize)]
struct Document {
    rule: Vec<Definition>,
}
#[derive(Deserialize)]
pub(crate) struct Definition {
    pub id: String,
    pub scopes: Vec<String>,
    pub pattern: String,
    #[serde(default)]
    pub excludes: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    pub priority: u32,
    pub confidence: Confidence,
    pub actions: Vec<String>,
    pub title_key: String,
    pub body_key: String,
    pub source: String,
}
pub(crate) struct Rule {
    pub definition: Definition,
    pub pattern: Regex,
    pub excludes: Vec<Regex>,
    pub requires: Vec<Regex>,
    pub scopes: Vec<SourceKind>,
}

pub(crate) fn rules() -> Result<&'static [Rule], &'static str> {
    static RULES: OnceLock<Result<Vec<Rule>, String>> = OnceLock::new();
    RULES
        .get_or_init(load)
        .as_ref()
        .map(Vec::as_slice)
        .map_err(String::as_str)
}

fn load() -> Result<Vec<Rule>, String> {
    let document: Document =
        toml::from_str(include_str!("../rules/common.toml")).map_err(|error| error.to_string())?;
    let mut ids = std::collections::HashSet::new();
    document
        .rule
        .into_iter()
        .map(|definition| {
            if !ids.insert(definition.id.clone())
                || !["codex", "pcl-ce"].contains(&definition.source.as_str())
            {
                return Err("invalid rule ID or attribution".to_owned());
            }
            let scopes = definition
                .scopes
                .iter()
                .map(|scope| parse_scope(scope))
                .collect::<Result<Vec<_>, _>>()?;
            if scopes.is_empty() {
                return Err("rule has no evidence scope".to_owned());
            }
            Ok(Rule {
                pattern: Regex::new(&definition.pattern).map_err(|error| error.to_string())?,
                excludes: compile(&definition.excludes)?,
                requires: compile(&definition.requires)?,
                definition,
                scopes,
            })
        })
        .collect()
}

fn parse_scope(scope: &str) -> Result<SourceKind, String> {
    match scope {
        "terminal-exception" => Ok(SourceKind::TerminalException),
        "exception-chain" => Ok(SourceKind::ExceptionChain),
        "log-event-error" => Ok(SourceKind::LogEventError),
        "hs-err-frame" => Ok(SourceKind::HsErrFrame),
        "jvm-stderr" => Ok(SourceKind::JvmStderr),
        "jvm-initialization" => Ok(SourceKind::JvmInitialization),
        "report-details" => Ok(SourceKind::ReportDetails),
        "exit" => Ok(SourceKind::Exit),
        _ => Err(format!("unknown rule scope: {scope}")),
    }
}

fn compile(patterns: &[String]) -> Result<Vec<Regex>, String> {
    patterns
        .iter()
        .map(|pattern| Regex::new(pattern).map_err(|error| error.to_string()))
        .collect()
}
