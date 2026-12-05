// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Rule;

/// Mojang's repository for legacy native classifiers with no stated URL.
#[axlauncher_attributes::compat(
    reason = "Default Maven root for pre-1.19 native classifiers that omit a stated download URL",
    remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
)]
const MOJANG_MAVEN: &str = "https://libraries.minecraft.net";

#[axlauncher_attributes::compat_scope]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    #[compat(
        reason = "Pre-1.19 manifests declare platform native archives via library.natives",
        remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
    )]
    #[serde(default)]
    pub natives: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    /// A Maven repository a loader names instead of listing a download.
    #[serde(default)]
    pub url: Option<String>,
    /// Whether the library belongs on the game's classpath. A loader sets this
    /// to false for a tool it runs itself.
    #[serde(default = "default_true")]
    pub include_in_classpath: bool,
}

fn default_true() -> bool {
    true
}

impl Library {
    /// The path this library's jar occupies under a Maven layout.
    ///
    /// A coordinate is `group:artifact:version[:classifier][@extension]`, and
    /// the layout nests it as `group/as/path/artifact/version/artifact-version
    /// [-classifier].extension`. Loaders such as Fabric name their Maven root
    /// in `url` and rely on this derivation instead of `downloads`.
    pub fn maven_path(&self) -> Option<PathBuf> {
        maven_path(&self.name)
    }

    /// The repository a derived download comes from.
    pub fn maven_root(&self) -> Option<&str> {
        self.url.as_deref().filter(|url| !url.is_empty())
    }

    /// The download the document states, or the one its coordinate implies.
    pub fn download(&self) -> Option<Artifact> {
        if self.is_native_only() {
            return None;
        }
        if let Some(artifact) = self
            .downloads
            .as_ref()
            .and_then(|downloads| downloads.artifact.as_ref())
        {
            return artifact.clone().with_derived_path(|| self.maven_path());
        }
        let root = self.maven_root()?;
        let path = self.maven_path()?;
        let relative = path.to_string_lossy().replace('\\', "/");
        Some(Artifact {
            url: Some(format!("{}/{relative}", root.trim_end_matches('/'))),
            path: relative,
            sha1: None,
            sha1_alternatives: Vec::new(),
            size: None,
        })
    }

    #[axlauncher_attributes::compat(
        reason = "Pre-1.19 manifests resolve native classifier downloads from downloads.classifiers or derived Maven paths",
        remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
    )]
    pub(crate) fn classifier_artifact(&self, classifier: &str) -> Option<Artifact> {
        let derive_path = || {
            let (coordinate, extension) = self.name.split_once('@').unwrap_or((&self.name, "jar"));
            maven_path(&format!("{coordinate}:{classifier}@{extension}"))
        };
        let artifact = self
            .downloads
            .as_ref()
            .and_then(|downloads| downloads.classifiers.as_ref())
            .and_then(|classifiers| classifiers.get(classifier));
        let mut artifact = match artifact {
            Some(artifact) => artifact.clone().with_derived_path(derive_path)?,
            None => Artifact {
                path: derive_path()?.to_str()?.replace('\\', "/"),
                url: None,
                sha1: None,
                sha1_alternatives: Vec::new(),
                size: None,
            },
        };
        if artifact.url.is_none() {
            let root = self.maven_root().unwrap_or(MOJANG_MAVEN);
            let path = artifact.path.replace('\\', "/");
            artifact.url = Some(format!("{}/{path}", root.trim_end_matches('/')));
        }
        Some(artifact)
    }

    /// Whether this library declares natives rather than Java classes.
    ///
    /// A legacy `natives` map selects a platform archive in place of the
    /// ordinary artifact. Java libraries are listed separately.
    #[axlauncher_attributes::compat(
        reason = "Pre-1.19 manifests declare native-only library entries via library.natives or classifier-only downloads",
        remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
    )]
    pub fn is_native_only(&self) -> bool {
        self.natives.is_some()
            || self
                .downloads
                .as_ref()
                .filter(|downloads| downloads.artifact.is_none())
                .and_then(|downloads| downloads.classifiers.as_ref())
                .is_some_and(|classifiers| classifiers.keys().any(|key| key.starts_with("native")))
    }

    /// Whether a four-part coordinate marks this as a native archive.
    pub fn is_classified_native(&self) -> bool {
        classifier(&self.name).is_some_and(|classifier| classifier.starts_with("natives-"))
    }

    /// The classifier part of the coordinate, when it has one.
    pub fn classifier(&self) -> Option<&str> {
        classifier(&self.name)
    }
}

/// The classifier in a `group:artifact:version[:classifier][@ext]` coordinate.
fn classifier(name: &str) -> Option<&str> {
    let without_extension = name.split('@').next().unwrap_or(name);
    without_extension.split(':').nth(3)
}

/// The Maven path a coordinate maps onto.
///
/// The rule is shared with the loader providers, which address their own
/// artifacts the same way, so it lives in the domain crate.
pub fn maven_path(coordinate: &str) -> Option<PathBuf> {
    axlauncher_domain::maven::path(coordinate)
}

#[axlauncher_attributes::compat_scope]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[compat(
        reason = "Pre-1.19 manifests declare platform native archives in downloads.classifiers",
        remove_when = "Minecraft versions prior to 1.19 and loaders using legacy natives maps are dropped"
    )]
    #[serde(default)]
    pub classifiers: Option<std::collections::BTreeMap<String, Artifact>>,
}

#[axlauncher_attributes::compat_scope]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Artifact {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[compat(
        reason = "Forge 1.7.10 to 1.12.2 inline installer profiles provide candidate SHA-1 checksum lists instead of single digests",
        remove_when = "Forge v1 inline installer support (pre-1.12.2 build 2851) is dropped"
    )]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sha1_alternatives: Vec<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub url: Option<String>,
}

impl Artifact {
    #[axlauncher_attributes::compat(
        reason = "Some third-party loader profiles omit downloads.artifact.path and rely on Maven coordinate derivation",
        remove_when = "All supported manifests and loader profiles state explicit artifact paths"
    )]
    fn with_derived_path(mut self, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<Self> {
        if self.path.is_empty() {
            self.path = fallback()?.to_str()?.replace('\\', "/");
        }
        Some(self)
    }
}
