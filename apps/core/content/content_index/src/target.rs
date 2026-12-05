// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Channel {
    Release,
    Beta,
    Alpha,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Beta => "beta",
            Self::Alpha => "alpha",
        }
    }

    pub(crate) fn stored(value: &str) -> Option<Self> {
        match value {
            "release" => Some(Self::Release),
            "beta" => Some(Self::Beta),
            "alpha" => Some(Self::Alpha),
            _ => None,
        }
    }
}

/// The game version, matching loaders and least stable allowed channel.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Target {
    loaders: Vec<String>,
    minecraft: String,
    channel: Channel,
}

impl Target {
    pub fn new(mut loaders: Vec<String>, minecraft: String, channel: Channel) -> Self {
        let mut seen = std::collections::BTreeSet::new();
        loaders.retain(|loader| seen.insert(loader.clone()));
        Self {
            loaders,
            minecraft,
            channel,
        }
    }

    pub fn for_installed(&self, installed: Channel) -> Self {
        Self {
            channel: self.channel.max(installed),
            ..self.clone()
        }
    }

    pub fn loaders(&self) -> &[String] {
        &self.loaders
    }
    pub fn minecraft(&self) -> &str {
        &self.minecraft
    }
    pub fn channel(&self) -> Channel {
        self.channel
    }

    pub(crate) fn key(&self) -> String {
        let mut loaders: Vec<_> = self.loaders.iter().map(String::as_str).collect();
        loaders.sort_unstable();
        format!(
            "{}|{}|{}",
            loaders.join(","),
            self.minecraft,
            self.channel.as_str()
        )
    }

    pub(crate) fn stored(key: &str) -> Option<Self> {
        let (loaders, rest) = key.split_once('|')?;
        let (minecraft, channel) = rest.split_once('|')?;
        Some(Self::new(
            loaders.split(',').map(str::to_owned).collect(),
            minecraft.to_owned(),
            Channel::stored(channel)?,
        ))
    }
}
