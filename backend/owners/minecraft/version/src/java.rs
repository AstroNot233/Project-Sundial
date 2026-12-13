use axlauncher_spi::mc_version::{JavaVersion, JavaVersionKind, JavaVersionParser};

/// Classifies a Mojang catalog entry without changing its ID.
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
        historical => historical_catalog_kind(historical)?,
    };
    Some(JavaVersion::new(id, kind))
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.0 Mojang version manifests identify historical catalog entries with old_ types",
    remove_when = "Pre-1.0 Minecraft catalog support is dropped"
)]
fn historical_catalog_kind(manifest_type: &str) -> Option<JavaVersionKind> {
    [
        ("old_beta", JavaVersionKind::OldBeta),
        ("old_alpha", JavaVersionKind::OldAlpha),
    ]
    .into_iter()
    .find_map(|(tag, kind)| (tag == manifest_type).then_some(kind))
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
