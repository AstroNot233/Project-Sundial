// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    Modrinth,
    CurseForge,
}

macro_rules! reference {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
        #[serde(try_from = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(platform: Platform, id: impl std::fmt::Display) -> Self {
                Self(format!("{platform}:{id}"))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn id(&self) -> &str {
                self.0.split_once(':').map_or(self.as_str(), |(_, id)| id)
            }

            pub fn platform(&self) -> Option<Platform> {
                parse_platform(self.0.split_once(':')?.0)
            }

            /// A provider-qualified identifier with a valid provider and ID.
            pub fn parse(value: &str) -> Option<Self> {
                let (platform, id) = value.split_once(':')?;
                let platform = parse_platform(platform)?;
                match platform {
                    Platform::Modrinth if valid_modrinth_id(id) => Some(Self::new(platform, id)),
                    Platform::CurseForge => id
                        .parse::<std::num::NonZeroU32>()
                        .ok()
                        .map(|id| Self::new(platform, id)),
                    _ => None,
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(&value).ok_or("invalid catalog reference")
            }
        }
    };
}

reference!(ProjectRef);
reference!(VersionRef);

impl std::fmt::Display for Platform {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Modrinth => "modrinth",
            Self::CurseForge => "curseforge",
        })
    }
}

fn valid_modrinth_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn parse_platform(name: &str) -> Option<Platform> {
    match name {
        "modrinth" => Some(Platform::Modrinth),
        "curseforge" => Some(Platform::CurseForge),
        _ => None,
    }
}
