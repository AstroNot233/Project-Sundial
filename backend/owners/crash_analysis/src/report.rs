// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Debug, Clone, Default)]
pub struct Throwable {
    pub class: String,
    pub message: String,
    pub frames: Vec<String>,
    pub line: usize,
}
#[derive(Debug, Clone, Default)]
pub struct ExceptionChain {
    pub top: Option<Throwable>,
    pub causes: Vec<Throwable>,
}
#[derive(Debug, Clone, Default)]
pub struct CrashReport {
    pub description: Option<String>,
    exception: ExceptionChain,
    pub suspected_mods: Vec<String>,
    pub mods: Vec<String>,
    pub java: Option<String>,
    pub gpu: Option<String>,
    pub minecraft_version: Option<String>,
    pub(crate) details: Vec<(usize, String)>,
}

impl CrashReport {
    pub fn parse(text: &str) -> Self {
        let mut report = Self::default();
        for (line, text) in text.lines().enumerate() {
            parse_line(&mut report, line + 1, text);
        }
        report
    }
    pub fn terminal_exception(&self) -> Option<&Throwable> {
        self.exception.causes.last().or(self.exception.top.as_ref())
    }

    pub fn exceptions(&self) -> impl Iterator<Item = &Throwable> {
        self.exception.top.iter().chain(&self.exception.causes)
    }
}

fn parse_line(report: &mut CrashReport, line: usize, text: &str) {
    let trimmed = text.trim();
    if [
        "Block location:",
        "Entity's Exact location:",
        "Failure message:",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix))
    {
        report
            .details
            .push((line, trimmed.chars().take(500).collect()));
    }
    if let Some(value) = trimmed.strip_prefix("Description:") {
        report.description = Some(value.trim().to_owned());
        report
            .details
            .push((line, value.trim().chars().take(500).collect()));
    }
    if let Some(value) = trimmed.strip_prefix("Minecraft Version:") {
        report.minecraft_version = Some(value.trim().to_owned());
    }
    if let Some(value) = trimmed.strip_prefix("Java Version:") {
        report.java = Some(value.trim().to_owned());
    }
    if let Some(value) = trimmed.strip_prefix("Graphics card #0 name:") {
        report.gpu = Some(value.trim().to_owned());
    }
    if let Some(value) = trimmed.strip_prefix("Suspected Mods:") {
        report
            .suspected_mods
            .extend(value.split(',').map(|name| name.trim().to_owned()));
    }
    if trimmed.starts_with('|') || text.starts_with("\t\t") && trimmed.contains(": ") {
        report.mods.push(trimmed.chars().take(500).collect());
    }
    if let Some(cause) = trimmed.strip_prefix("Caused by: ") {
        if let Some(throwable) = throwable(cause, line) {
            report.exception.causes.push(throwable);
        }
        return;
    }
    if report.exception.top.is_none() {
        report.exception.top = throwable(trimmed, line);
    }
    if trimmed.starts_with("at ")
        && let Some(throwable) = report
            .exception
            .causes
            .last_mut()
            .or(report.exception.top.as_mut())
        && throwable.frames.len() < 128
    {
        throwable.frames.push(trimmed.chars().take(500).collect());
    }
}

fn throwable(text: &str, line: usize) -> Option<Throwable> {
    let (class, message) = text.split_once(':').unwrap_or((text, ""));
    if !class.contains('.')
        || class.contains(char::is_whitespace)
        || !["Exception", "Error", "Throwable"]
            .iter()
            .any(|suffix| class.ends_with(suffix))
    {
        return None;
    }
    Some(Throwable {
        class: class.to_owned(),
        message: message.trim().chars().take(4000).collect(),
        frames: Vec::new(),
        line,
    })
}
