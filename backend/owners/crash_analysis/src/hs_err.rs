// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Debug, Clone, Default)]
pub struct JvmFatalError {
    pub problematic_frame: Option<String>,
    pub siginfo: Option<String>,
    pub java_version: Option<String>,
    pub command_line: Option<String>,
}

impl JvmFatalError {
    pub fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        lines
            .by_ref()
            .find(|line| line.contains("Problematic frame:"));
        Self {
            problematic_frame: lines.next().map(|line| line.chars().take(1000).collect()),
            siginfo: field(text, "siginfo:", 1000),
            java_version: field(text, "JRE version:", 1000),
            command_line: field(text, "Command Line:", 4000),
        }
    }
}

fn field(text: &str, label: &str, limit: usize) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.trim_start_matches('#').trim().strip_prefix(label)?;
        Some(value.trim().chars().take(limit).collect())
    })
}
