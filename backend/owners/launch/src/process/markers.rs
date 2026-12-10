// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Default)]
pub(super) struct ConsoleScanner {
    in_event: bool,
    in_cdata: bool,
    message: String,
    level: Option<String>,
    logger: Option<String>,
    thread: Option<String>,
}

pub(super) enum ConsoleFact {
    Report(std::path::PathBuf),
    Unsaved,
    JvmInit,
    Native,
    Stopping,
    ReloadStarted,
    LoadingResources,
    Ready,
}

const MAX_MESSAGE: usize = 16 * 1024;

impl ConsoleScanner {
    pub(super) fn observe(&mut self, line: &str) -> Option<ConsoleFact> {
        if !self.in_event && line.trim_start().starts_with("<log4j:Event") {
            self.level = attribute(line, "level");
            self.logger = attribute(line, "logger");
            self.thread = attribute(line, "thread");
        }
        scan(self, line)
    }
    pub(super) fn record(
        &self,
        line: &str,
        stream: axlauncher_spi::game::Stream,
    ) -> Option<axlauncher_spi::game::ConsoleRecord> {
        if self.in_event {
            return None;
        }
        let xml = line.contains("</log4j:Event>");
        Some(axlauncher_spi::game::ConsoleRecord {
            stream,
            level: xml.then(|| self.level.clone()).flatten(),
            logger: xml.then(|| self.logger.clone()).flatten(),
            thread: xml.then(|| self.thread.clone()).flatten(),
            text: if xml {
                self.message.clone()
            } else {
                line.to_owned()
            },
        })
    }
    fn append(&mut self, text: &str) {
        let available = MAX_MESSAGE.saturating_sub(self.message.len());
        let mut end = available.min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.message.push_str(&text[..end]);
    }
}

fn scan(scanner: &mut ConsoleScanner, line: &str) -> Option<ConsoleFact> {
    if !scanner.in_event {
        if !line.trim_start().starts_with("<log4j:Event") {
            return plain(line);
        }
        scanner.in_event = true;
        scanner.message.clear();
    }
    let mut remaining = line;
    while !remaining.is_empty() {
        let (rest, ended) = fragment(scanner, remaining);
        if ended {
            return stage(&scanner.message);
        }
        remaining = rest;
    }
    None
}

fn fragment<'a>(scanner: &mut ConsoleScanner, remaining: &'a str) -> (&'a str, bool) {
    if scanner.in_cdata {
        let Some((text, rest)) = remaining.split_once("]]>") else {
            scanner.append(remaining);
            scanner.append("\n");
            return ("", false);
        };
        scanner.append(text);
        scanner.in_cdata = false;
        return (rest, false);
    }
    if let Some(rest) = remaining.strip_prefix("<![CDATA[") {
        scanner.in_cdata = true;
        return (rest, false);
    }
    if remaining.starts_with("</log4j:Event>") {
        scanner.in_event = false;
        return ("", true);
    }
    (
        remaining.split_once('>').map_or("", |(_, rest)| rest),
        false,
    )
}

fn attribute(line: &str, name: &str) -> Option<String> {
    line.split_once(&format!("{name}=\""))?
        .1
        .split_once('"')
        .map(|(value, _)| value.chars().take(256).collect())
}

fn plain(line: &str) -> Option<ConsoleFact> {
    if line.contains("[CHAT]") {
        return None;
    }
    if let Some(path) = line.strip_prefix("#@!@# Game crashed! Crash report saved to: #@!@# ") {
        return Some(ConsoleFact::Report(std::path::PathBuf::from(path.trim())));
    }
    if line.starts_with("#@?@# Game crashed! Crash report could not be saved. #@?@#") {
        return Some(ConsoleFact::Unsaved);
    }
    if [
        "Could not create the Java Virtual Machine.",
        "Error occurred during initialization of VM",
        "A fatal exception has occurred. Program will exit.",
    ]
    .iter()
    .any(|marker| line.contains(marker))
    {
        return Some(ConsoleFact::JvmInit);
    }
    if line.contains("A fatal error has been detected by the Java Runtime Environment") {
        return Some(ConsoleFact::Native);
    }
    plain_stage(line)
}

#[axlauncher_attributes::compat(
    reason = "Pre-log4j games print chat as plain text",
    remove_when = "Minecraft versions before 1.7 are dropped"
)]
fn plain_stage(line: &str) -> Option<ConsoleFact> {
    stage(line)
}

fn stage(line: &str) -> Option<ConsoleFact> {
    if line.contains("[CHAT]") {
        return None;
    }
    if line.trim_end().ends_with("Stopping!") {
        return Some(ConsoleFact::Stopping);
    }
    if line.contains("Starting integrated minecraft server version ")
        || line
            .split_once("Connecting to ")
            .is_some_and(|(_, address)| {
                address.rsplit_once(", ").is_some_and(|(host, port)| {
                    !host.is_empty() && port.trim().parse::<u16>().is_ok()
                })
            })
    {
        return Some(ConsoleFact::Ready);
    }
    if line.contains("Reloading ResourceManager") {
        return Some(ConsoleFact::ReloadStarted);
    }
    if line.contains("Created: ") && line.trim_end().ends_with("-atlas") {
        return Some(ConsoleFact::LoadingResources);
    }
    None
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/launch/src/process/markers.rs"]
mod tests;
