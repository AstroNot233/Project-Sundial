// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    Analysis, AnalysisInput, Confidence, CrashReport, Evidence, Finding, JvmFatalError, LogEvent,
    SourceKind, Unrecognized, analyzers, rules,
};
use axlauncher_spi::game::GameTermination;
use axlauncher_spi::game::Stream;

pub fn analyze(input: &AnalysisInput<'_>) -> Analysis {
    if !matches!(
        input.termination,
        GameTermination::StartupFailed(_) | GameTermination::Crashed(_)
    ) {
        return Analysis::default();
    }
    let report = CrashReport::parse(input.report.unwrap_or_default());
    let evidence = evidence(input, &report);
    let Ok(rules) = rules::rules() else {
        return Analysis {
            unrecognized: Some(unknown(&report, &evidence)),
            ..Default::default()
        };
    };
    let mut candidates = Vec::new();
    for rule in rules {
        match_rule(rule, &evidence, &mut candidates);
    }
    candidates.sort_by_key(|(rank, priority, finding)| {
        (
            std::cmp::Reverse(*rank),
            std::cmp::Reverse(*priority),
            finding.id,
        )
    });
    let mut findings: Vec<Finding> = Vec::new();
    for (_, _, finding) in candidates {
        merge(&mut findings, finding);
    }
    analyzers::refine(input.mods, &mut findings);
    let primary = findings
        .iter()
        .position(|finding| {
            finding
                .evidence
                .iter()
                .any(|evidence| evidence.source != SourceKind::LogEventError)
        })
        .map(|position| findings.remove(position));
    Analysis {
        unrecognized: primary.is_none().then(|| unknown(&report, &evidence)),
        primary,
        secondary: findings,
    }
}

fn match_rule(
    rule: &'static rules::Rule,
    evidence: &[Evidence],
    candidates: &mut Vec<(u8, u32, Finding)>,
) {
    for item in evidence
        .iter()
        .filter(|item| rule.scopes.contains(&item.source))
    {
        let Some(captures) = rule.pattern.captures(&item.text) else {
            continue;
        };
        if rule
            .excludes
            .iter()
            .any(|pattern| pattern.is_match(&item.text))
            || !rule
                .requires
                .iter()
                .all(|pattern| evidence.iter().any(|item| pattern.is_match(&item.text)))
        {
            continue;
        }
        let captures = rule
            .pattern
            .capture_names()
            .flatten()
            .filter_map(|name| {
                captures
                    .name(name)
                    .map(|value| (name.to_owned(), value.as_str().chars().take(500).collect()))
            })
            .collect();
        candidates.push((
            rank(item.source),
            rule.definition.priority,
            Finding {
                id: &rule.definition.id,
                confidence: if item.source == SourceKind::LogEventError {
                    Confidence::Medium
                } else {
                    rule.definition.confidence
                },
                captures,
                mods: Vec::new(),
                actions: rule.definition.actions.clone(),
                evidence: vec![item.clone()],
                title_key: &rule.definition.title_key,
                body_key: &rule.definition.body_key,
            },
        ));
    }
}

/// Extracts bounded evidence from each run-local source before matching.
fn evidence(input: &AnalysisInput<'_>, report: &CrashReport) -> Vec<Evidence> {
    let mut evidence = report_evidence(report);
    if let Some(frame) = JvmFatalError::parse(input.hs_err.unwrap_or_default()).problematic_frame {
        push(&mut evidence, SourceKind::HsErrFrame, 1, &frame);
    }
    let raw_logs =
        [input.latest, input.debug].map(|text| LogEvent::parse(text.unwrap_or_default()));
    if report.terminal_exception().is_none() {
        push_fatal(&mut evidence, &raw_logs, input.console);
    }
    push_console(&mut evidence, input.console, input.ready);
    for event in raw_logs
        .iter()
        .flatten()
        .rev()
        .filter(|event| matches!(event.level.as_str(), "ERROR" | "FATAL"))
    {
        push(
            &mut evidence,
            SourceKind::LogEventError,
            event.line,
            &event.message,
        );
    }
    push(
        &mut evidence,
        SourceKind::Exit,
        0,
        &format!("{:?} {:?}", input.termination, input.exit),
    );
    evidence
}

fn report_evidence(report: &CrashReport) -> Vec<Evidence> {
    let mut evidence = Vec::new();
    if let Some(terminal) = report.terminal_exception() {
        push(
            &mut evidence,
            SourceKind::TerminalException,
            terminal.line,
            &format!("{}: {}", terminal.class, terminal.message),
        );
    }
    for cause in report.exceptions() {
        push(
            &mut evidence,
            SourceKind::ExceptionChain,
            cause.line,
            &format!("{}: {}", cause.class, cause.message),
        );
    }
    for (line, detail) in &report.details {
        push(&mut evidence, SourceKind::ReportDetails, *line, detail);
    }
    evidence
}

fn push_console(
    evidence: &mut Vec<Evidence>,
    console: &[axlauncher_spi::game::ConsoleRecord],
    ready: bool,
) {
    for (line, record) in console.iter().enumerate().rev() {
        if record.stream == Stream::Stderr && record.level.is_none() {
            push(evidence, SourceKind::JvmStderr, line + 1, &record.text);
        }
        if !ready
            && record.stream == Stream::Stdout
            && record.level.is_none()
            && ((record
                .text
                .starts_with("Could not reserve enough space for ")
                && record.text.ends_with(" object heap"))
                || record.text.starts_with("Invalid maximum heap size"))
        {
            push(
                evidence,
                SourceKind::JvmInitialization,
                line + 1,
                &record.text,
            );
        }
        if matches!(record.level.as_deref(), Some("ERROR" | "FATAL")) {
            push(evidence, SourceKind::LogEventError, line + 1, &record.text);
        }
    }
}

fn push_fatal(
    evidence: &mut Vec<Evidence>,
    logs: &[Vec<LogEvent>; 2],
    console: &[axlauncher_spi::game::ConsoleRecord],
) {
    if let Some(event) = logs
        .iter()
        .find_map(|events| events.iter().rfind(|event| event.level == "FATAL"))
    {
        push(
            evidence,
            SourceKind::TerminalException,
            event.line,
            &event.message,
        );
    } else if let Some((line, record)) = console
        .iter()
        .enumerate()
        .rfind(|(_, record)| record.level.as_deref() == Some("FATAL"))
    {
        push(
            evidence,
            SourceKind::TerminalException,
            line + 1,
            &record.text,
        );
    }
}

fn push(evidence: &mut Vec<Evidence>, source: SourceKind, line: usize, text: &str) {
    if evidence.len() >= 8000 {
        return;
    }
    evidence.push(Evidence {
        source,
        line,
        text: text.chars().take(500).collect(),
    });
}

fn rank(source: SourceKind) -> u8 {
    match source {
        SourceKind::TerminalException => 6,
        SourceKind::HsErrFrame => 5,
        SourceKind::JvmInitialization | SourceKind::JvmStderr => 4,
        SourceKind::ExceptionChain | SourceKind::ReportDetails => 3,
        SourceKind::Exit => 2,
        SourceKind::LogEventError => 1,
    }
}
fn unknown(report: &CrashReport, evidence: &[Evidence]) -> Unrecognized {
    Unrecognized {
        terminal_exception: evidence
            .iter()
            .find(|item| item.source == SourceKind::TerminalException)
            .map(|item| item.text.clone()),
        suspected_mods: report.suspected_mods.clone(),
    }
}
fn merge(findings: &mut Vec<Finding>, finding: Finding) {
    let Some(previous) = findings
        .iter_mut()
        .find(|previous| previous.id == finding.id)
    else {
        findings.push(finding);
        return;
    };
    for capture in finding.captures {
        if previous.captures.len() < 12 && !previous.captures.contains(&capture) {
            previous.captures.push(capture);
        }
    }
    for item in finding.evidence {
        if previous.evidence.len() < 8 && !previous.evidence.contains(&item) {
            previous.evidence.push(item);
        }
    }
}
