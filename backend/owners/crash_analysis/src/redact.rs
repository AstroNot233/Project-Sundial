// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use regex::{Captures, Regex};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct RedactionCounts {
    pub tokens: u32,
    pub user_paths: u32,
    pub ips: u32,
    pub player: u32,
}

pub struct Redactor {
    tokens: Regex,
    paths: Regex,
    ipv4: Regex,
    ipv6: Regex,
    identity: Option<Regex>,
    user: Option<Regex>,
    known_paths: Vec<(Regex, &'static str)>,
    secrets: Vec<String>,
}

impl Redactor {
    pub fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            tokens: Regex::new(
                r#"(?i)((?:--(?:accessToken|uuid|xuid|clientId)(?:["']?[ \t]*,[ \t]*|[ \t]*=[ \t]*|\s+)|["']?(?:accessToken|authToken|refreshToken|sessionToken)["']?\s*[:=]\s*|Session ID is token:)["']?)(\[redacted\]|[^\s"',;\]]+)"#,
            )?,
            paths: Regex::new(
                r"(?i)(?:[a-z]:[\\/]Users[\\/][^\\/\s]+|/home/[^/\s]+|/Users/[^/\s]+|USERNAME=[^\s]+|user\.home=[^\r\n]+)",
            )?,
            ipv4: Regex::new(r"(?:[0-9]{1,3}\.){3}[0-9]{1,3}")?,
            ipv6: Regex::new(r"(?i)(?:[0-9a-f]{0,4}:){2,}[0-9a-f:.]{0,39}(?:%[a-z0-9]+)?")?,
            identity: None,
            user: None,
            known_paths: Vec::new(),
            secrets: Vec::new(),
        })
    }

    pub fn with_identity(
        mut self,
        player: &str,
        uuid: &str,
        xuid: Option<&str>,
    ) -> Result<Self, regex::Error> {
        let mut patterns = Vec::new();
        if player.chars().count() >= 3 {
            Vec::push(&mut patterns, format!(r"\b{}\b", regex::escape(player)));
        }
        if !uuid.is_empty() {
            patterns.push(regex::escape(uuid));
        }
        patterns.extend(uuid_forms(uuid));
        if let Some(xuid) = xuid.filter(|value| !value.is_empty()) {
            patterns.push(regex::escape(xuid));
        }
        if !patterns.is_empty() {
            self.identity = Some(Regex::new(&format!("(?i)(?:{})", patterns.join("|")))?);
        }
        Ok(self)
    }

    pub fn with_user(mut self, user: Option<&str>) -> Result<Self, regex::Error> {
        self.user = user
            .filter(|user| user.chars().count() >= 3)
            .map(|user| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(user))))
            .transpose()?;
        Ok(self)
    }

    pub fn with_paths<'a>(
        mut self,
        paths: impl IntoIterator<Item = (&'a Path, &'static str)>,
    ) -> Result<Self, regex::Error> {
        self.known_paths = paths
            .into_iter()
            .filter_map(|(path, placeholder)| {
                let pattern = path_pattern(&path.to_string_lossy());
                (!pattern.is_empty())
                    .then(|| Regex::new(&pattern).map(|pattern| (pattern, placeholder)))
            })
            .collect::<Result<_, _>>()?;
        Ok(self)
    }

    pub fn with_secrets(mut self, secrets: Vec<String>) -> Self {
        self.secrets = secrets
            .into_iter()
            .filter(|secret| !secret.is_empty())
            .collect();
        self.secrets
            .sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        self
    }

    pub fn redact(&self, text: &str) -> (String, RedactionCounts) {
        let mut counts = RedactionCounts::default();
        let mut text = text.to_owned();
        for secret in &self.secrets {
            counts.tokens += text.matches(secret).count() as u32;
            text = text.replace(secret, "[redacted]");
        }
        text = self
            .tokens
            .replace_all(&text, |captures: &Captures<'_>| {
                counts.tokens += u32::from(!captures[2].eq_ignore_ascii_case("[redacted]"));
                format!("{}[redacted]", &captures[1])
            })
            .into_owned();
        let text = self.redact_paths(&text, &mut counts);
        (text, counts)
    }

    fn redact_paths(&self, text: &str, counts: &mut RedactionCounts) -> String {
        let mut ranges = self
            .known_paths
            .iter()
            .flat_map(|(path, replacement)| {
                path.find_iter(text)
                    .map(|matched| (matched.range(), *replacement))
            })
            .chain(
                self.paths
                    .find_iter(text)
                    .map(|matched| (matched.range(), "[user-path]")),
            )
            .collect::<Vec<_>>();
        ranges.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.len())));
        let mut result = String::new();
        let mut previous = 0;
        let mut selected = ranges.into_iter();
        while let Some((range, placeholder)) = selected.find(|(range, _)| range.start >= previous) {
            result.push_str(&self.redact_identifiers(&text[previous..range.start], counts));
            result.push_str(placeholder);
            counts.user_paths += 1;
            previous = range.end;
        }
        result.push_str(&self.redact_identifiers(&text[previous..], counts));
        result
    }

    fn redact_identifiers(&self, text: &str, counts: &mut RedactionCounts) -> String {
        let text = self.user.as_ref().map_or_else(
            || text.to_owned(),
            |user| replace(user, text, "[user]", &mut counts.user_paths),
        );
        let mut text = addresses(&self.ipv4, &text, &mut counts.ips);
        text = addresses(&self.ipv6, &text, &mut counts.ips);
        if let Some(identity) = &self.identity {
            text = replace(identity, &text, "[player]", &mut counts.player);
        }
        text
    }
}

fn path_pattern(text: &str) -> String {
    let text = text.trim_end_matches(['\\', '/']);
    if text.is_empty() {
        return String::new();
    }
    let separator = r"[\\/]+";
    let windows = text.as_bytes().get(1) == Some(&b':') || text.starts_with(r"\\");
    if !windows {
        return regex::escape(text);
    }
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    let unc = text
        .strip_prefix(r"UNC\")
        .or_else(|| text.strip_prefix(r"\\"));
    let parts = unc
        .unwrap_or(text)
        .split(['\\', '/'])
        .map(regex::escape)
        .collect::<Vec<_>>();
    let prefix = if unc.is_some() {
        r"(?:\\\\\?\\UNC\\|[\\/]{2})"
    } else {
        r"(?:\\\\\?\\)?"
    };
    format!("(?i){prefix}{}", parts.join(separator))
}

fn uuid_forms(uuid: &str) -> Option<String> {
    let simple = uuid.replace('-', "");
    if simple.len() != 32 || !simple.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-?{}-?{}-?{}-?{}",
        &simple[..8],
        &simple[8..12],
        &simple[12..16],
        &simple[16..20],
        &simple[20..]
    ))
}

fn replace(pattern: &Regex, text: &str, replacement: &str, count: &mut u32) -> String {
    pattern
        .replace_all(text, |_: &Captures<'_>| {
            *count += 1;
            replacement.to_owned()
        })
        .into_owned()
}

fn addresses(pattern: &Regex, text: &str, count: &mut u32) -> String {
    let mut result = String::with_capacity(text.len());
    let mut previous = 0;
    for matched in pattern.find_iter(text) {
        result.push_str(&text[previous..matched.start()]);
        let prefix = &text[..matched.start()];
        let suffix = &text[matched.end()..];
        let address = matched
            .as_str()
            .split('%')
            .next()
            .and_then(|address| address.parse::<std::net::IpAddr>().ok());
        let exempt = address
            .is_none_or(|address| address.is_loopback() || address.is_unspecified())
            || prefix.ends_with('.')
            || suffix.starts_with('.')
            || prefix.split_whitespace().next_back().is_some_and(|word| {
                word.trim_matches([':', '='])
                    .eq_ignore_ascii_case("version")
            });
        if exempt {
            result.push_str(matched.as_str());
        } else {
            result.push_str("[ip]");
            *count += 1;
        }
        previous = matched.end();
    }
    result.push_str(&text[previous..]);
    result
}
