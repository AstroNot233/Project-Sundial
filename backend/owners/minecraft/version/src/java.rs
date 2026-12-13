use axlauncher_spi::mc_version::{JavaVersion, JavaVersionKind, JavaVersionParser};

/// Classifies a Mojang catalog entry without changing its ID.
#[axlauncher_attributes::compat_scope]
pub fn classify_java<'input>(
    id: &'input str,
    manifest_type: Option<&str>,
) -> Option<JavaVersion<'input>> {
    let kind = match manifest_type? {
        "release" => JavaVersionKind::Release,
        "snapshot" => split_development(id)
            .map_or(JavaVersionKind::Snapshot, |(_, development)| {
                development.kind
            }),
        #[compat(
            reason = "Pre-1.0 Minecraft Beta entries use catalog type old_beta in Mojang version manifests",
            remove_when = "Pre-1.0 Minecraft Beta catalog support is dropped"
        )]
        "old_beta" => JavaVersionKind::OldBeta,
        #[compat(
            reason = "Pre-1.0 Minecraft Alpha entries use catalog type old_alpha in Mojang version manifests",
            remove_when = "Pre-1.0 Minecraft Alpha catalog support is dropped"
        )]
        "old_alpha" => JavaVersionKind::OldAlpha,
        _ => return None,
    };
    Some(JavaVersion::new(id, kind))
}

/// The same built-in classifier when a caller explicitly composes SPI parsers.
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltinJavaVersionParser;

impl JavaVersionParser for BuiltinJavaVersionParser {
    fn parse<'input>(
        &self,
        id: &'input str,
        manifest_type: Option<&str>,
    ) -> Option<JavaVersion<'input>> {
        classify_java(id, manifest_type)
    }
}

#[derive(Debug)]
pub(super) struct Development<'id> {
    kind: JavaVersionKind,
    number: &'id str,
}

impl Development<'_> {
    pub(super) fn matches(&self, selector: &str) -> bool {
        let tag = match self.kind {
            JavaVersionKind::Snapshot => "snapshot",
            JavaVersionKind::PreRelease => "pre",
            JavaVersionKind::ReleaseCandidate => "rc",
            _ => return false,
        };
        selector.split_once('-') == Some((tag, self.number))
    }
}

pub(super) fn split_development(id: &str) -> Option<(&str, Development<'_>)> {
    use JavaVersionKind::{PreRelease, ReleaseCandidate, Snapshot};

    [
        ("-snapshot-", Snapshot),
        ("-pre-", PreRelease),
        ("-release-candidate-", ReleaseCandidate),
        ("-rc-", ReleaseCandidate),
    ]
    .into_iter()
    .chain(historical_development_separators())
    .find_map(|(separator, kind)| {
        let (base, number) = id.rsplit_once(separator)?;
        (base.contains('.') && base.split('.').all(is_number) && is_number(number))
            .then_some((base, Development { kind, number }))
    })
}

#[axlauncher_attributes::compat(
    reason = "Minecraft 1.14 to 1.14.2 spelled pre-releases with spaces and pre-26.1 releases omitted the trailing hyphen (-preN, -rcN)",
    remove_when = "Minecraft versions prior to 26.1 are dropped"
)]
fn historical_development_separators() -> [(&'static str, JavaVersionKind); 3] {
    [
        (" Pre-Release ", JavaVersionKind::PreRelease),
        ("-pre", JavaVersionKind::PreRelease),
        ("-rc", JavaVersionKind::ReleaseCandidate),
    ]
}

pub(super) fn is_number(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/minecraft/version/src/java.rs"]
mod tests;
