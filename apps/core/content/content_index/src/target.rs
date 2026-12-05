// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    Modrinth,
    CurseForge,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::CurseForge => "curseforge",
        }
    }
}

macro_rules! reference {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(platform: Platform, id: impl std::fmt::Display) -> Self {
                Self(format!("{}:{id}", platform.as_str()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn id(&self) -> &str {
                self.0.split_once(':').map_or(self.as_str(), |(_, id)| id)
            }

            pub fn platform(&self) -> Option<Platform> {
                let (platform, _) = self.0.split_once(':')?;
                [Platform::Modrinth, Platform::CurseForge]
                    .into_iter()
                    .find(|item| item.as_str() == platform)
            }

            pub(crate) fn stored(value: String) -> Self {
                Self(value)
            }
        }
    };
}

reference!(ProjectRef);
reference!(VersionRef);

impl ProjectRef {
    /// Provider-qualified project IDs used in content plans.
    pub fn parse(value: &str) -> Option<Self> {
        let (platform, id) = value.split_once(':')?;
        match platform {
            "modrinth"
                if !id.is_empty()
                    && id.len() <= 128
                    && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
            {
                Some(Self::new(Platform::Modrinth, id))
            }
            "curseforge" => id
                .parse::<std::num::NonZeroU32>()
                .ok()
                .map(|id| Self::new(Platform::CurseForge, id)),
            _ => None,
        }
    }
}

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
