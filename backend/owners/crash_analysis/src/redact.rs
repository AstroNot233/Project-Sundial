// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use regex::{Captures, Regex};
use serde::Serialize;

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
    home: Option<Regex>,
    secrets: Vec<String>,
}

impl Redactor {
    pub fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            tokens: Regex::new(
                r#"(?i)((?:--(?:accessToken|uuid|xuid|clientId)\s+|["']?(?:accessToken|authToken|refreshToken|sessionToken)["']?\s*[:=]\s*["']?|Session ID is token:))([^\s"',;]+)"#,
            )?,
            paths: Regex::new(
                r"(?i)(?:[a-z]:[\\/]Users[\\/][^\\/\s]+|/home/[^/\s]+|/Users/[^/\s]+|USERNAME=[^\s]+|user\.home=[^\r\n]+)",
            )?,
            ipv4: Regex::new(r"(?:[0-9]{1,3}\.){3}[0-9]{1,3}")?,
            ipv6: Regex::new(r"(?i)(?:[0-9a-f]{0,4}:){2,}[0-9a-f:.]{0,39}(?:%[a-z0-9]+)?")?,
            identity: None,
            home: None,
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

    pub fn with_home(mut self, home: Option<&str>) -> Result<Self, regex::Error> {
        self.home = home
            .filter(|home| !home.is_empty())
            .map(|home| Regex::new(&format!("(?i){}", regex::escape(home))))
            .transpose()?;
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
                counts.tokens += 1;
                format!("{}[redacted]", &captures[1])
            })
            .into_owned();
        if let Some(home) = &self.home {
            text = replace(home, &text, "[home]", &mut counts.user_paths);
        }
        text = replace(&self.paths, &text, "[user-path]", &mut counts.user_paths);
        text = addresses(&self.ipv4, &text, &mut counts.ips);
        text = addresses(&self.ipv6, &text, &mut counts.ips);
        if let Some(identity) = &self.identity {
            text = replace(identity, &text, "[player]", &mut counts.player);
        }
        (text, counts)
    }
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
