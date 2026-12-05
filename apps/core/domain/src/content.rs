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

            /// A provider-qualified identifier with a valid provider and ID.
            pub fn parse(value: &str) -> Option<Self> {
                let (platform, id) = value.split_once(':')?;
                match platform {
                    "modrinth" if valid_modrinth_id(id) => Some(Self::new(Platform::Modrinth, id)),
                    "curseforge" => id
                        .parse::<std::num::NonZeroU32>()
                        .ok()
                        .map(|id| Self::new(Platform::CurseForge, id)),
                    _ => None,
                }
            }
        }
    };
}

reference!(ProjectRef);
reference!(VersionRef);

fn valid_modrinth_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}
