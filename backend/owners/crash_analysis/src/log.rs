// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Debug, Clone)]
pub struct LogEvent {
    pub level: String,
    pub thread: String,
    pub logger: Option<String>,
    pub message: String,
    pub line: usize,
}

impl LogEvent {
    pub fn parse(text: &str) -> Vec<Self> {
        let mut events = Vec::new();
        for (line, text) in text.lines().enumerate() {
            append(&mut events, line + 1, text);
        }
        events
    }
}

fn append(events: &mut Vec<LogEvent>, line: usize, text: &str) {
    let Some((thread, level, logger, message)) = fields(text) else {
        if let Some(event) = events.last_mut()
            && event.message.len() < 64 * 1024
        {
            event.message.push('\n');
            event.message.extend(text.chars().take(4000));
        }
        return;
    };
    events.push(LogEvent {
        level: level.to_owned(),
        thread: thread.to_owned(),
        logger: logger.map(str::to_owned),
        message: message.chars().take(64 * 1024).collect(),
        line,
    });
}

fn fields(text: &str) -> Option<(&str, &str, Option<&str>, &str)> {
    let (_, text) = text.strip_prefix('[')?.split_once("] [")?;
    let (header, text) = text.split_once(']')?;
    let (thread, level) = header.rsplit_once('/')?;
    if let Some(message) = text.strip_prefix(": ") {
        return Some((thread, level, None, message));
    }
    if let Some(text) = text.strip_prefix(" [") {
        let (logger, message) = text.split_once("]: ")?;
        let logger = logger.split_once('/').map_or(logger, |(name, _)| name);
        return Some((thread, level, Some(logger), message));
    }
    let (logger, message) = text.strip_prefix(" (")?.split_once("): ")?;
    Some((thread, level, Some(logger), message))
}
