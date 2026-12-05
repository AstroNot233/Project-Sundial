// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fmt;
use std::str::FromStr;

/// A slash-separated relative path within an instance.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentPath(String);

#[derive(Debug, thiserror::Error)]
#[error("expected an instance-relative file path")]
pub struct InvalidContentPath;

impl ContentPath {
    pub fn new(path: String) -> Result<Self, InvalidContentPath> {
        if path.contains('\0') || path.split('/').any(invalid_component) {
            return Err(InvalidContentPath);
        }
        Ok(Self(path))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn invalid_component(component: &str) -> bool {
    matches!(component, "" | "." | "..")
        || component.as_bytes().get(1) == Some(&b':')
        || (cfg!(windows) && (component.contains(['\\', ':']) || component.ends_with(['.', ' '])))
}

/// A complete file's SHA-1 in lowercase hexadecimal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha1(String);

#[derive(Debug, thiserror::Error)]
#[error("expected a 40-digit hexadecimal SHA-1")]
pub struct InvalidSha1;

impl Sha1 {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Sha1 {
    type Err = InvalidSha1;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 40 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(InvalidSha1);
        }
        Ok(Self(value.to_ascii_lowercase()))
    }
}

impl fmt::Display for Sha1 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
