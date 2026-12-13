use crate::java::is_number;

use super::BuildDetails;

#[axlauncher_attributes::compat(
    reason = "Historical 4-component Forge builds (such as 1.7.10 and 1.8.9) repeat -<mc_version> at the end of the Maven version",
    remove_when = "Forge versions with 4-component build numbers and trailing game suffixes are dropped"
)]
const HISTORICAL_BUILD_COMPONENTS: usize = 4;

#[axlauncher_attributes::compat_scope]
#[derive(Debug)]
pub(super) struct Target {
    prefix: String,
    #[compat(
        reason = "Historical 4-component Forge builds repeat -<mc_version> at the end of the Maven version",
        remove_when = "Forge versions with 4-component build numbers and trailing game suffixes are dropped"
    )]
    repeated_game: String,
}

impl Target {
    pub(super) fn new(game: &str) -> Self {
        Self {
            prefix: format!("{game}-"),
            repeated_game: format!("-{game}"),
        }
    }

    pub(super) fn coordinates(&self, requested: &str) -> Option<(String, Option<String>)> {
        let primary = if requested.starts_with(&self.prefix) {
            requested.to_owned()
        } else {
            format!("{}{requested}", self.prefix)
        };
        let build = self.parse(&primary)?.version;
        let alternate = self.alternate(&primary, build);
        Some((primary, alternate))
    }

    #[axlauncher_attributes::compat(
        reason = "Historical 4-component Forge builds publish installers with or without a trailing -<mc_version> suffix",
        remove_when = "Forge versions with 4-component build numbers and trailing game suffixes are dropped"
    )]
    fn alternate(&self, coordinate: &str, build: &str) -> Option<String> {
        let mut parts = build.split('.');
        if parts.clone().count() != HISTORICAL_BUILD_COMPONENTS || !parts.all(is_number) {
            return None;
        }
        Some(if coordinate.ends_with(&self.repeated_game) {
            format!("{}{build}", self.prefix)
        } else {
            format!("{coordinate}{}", self.repeated_game)
        })
    }

    pub(super) fn parse<'version>(
        &self,
        coordinate: &'version str,
    ) -> Option<BuildDetails<'version>> {
        let build = coordinate.strip_prefix(&self.prefix)?;
        if !build.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            return None;
        }
        Some(BuildDetails {
            version: build.strip_suffix(&self.repeated_game).unwrap_or(build),
            stable: None,
            alias: None,
        })
    }
}
