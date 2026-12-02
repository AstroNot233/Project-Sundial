// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Rule;

/// SHA-1 of the 22-byte empty ZIP published for legacy native-only libraries.
const EMPTY_ZIP_SHA1: &str = "b04f3ee8f5e43fa3b162981b50bb72fe1acabb33";
const EMPTY_ZIP_SIZE: u64 = 22;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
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

    pub(crate) fn classifier_artifact(&self, classifier: &str) -> Option<Artifact> {
        let artifact = self
            .downloads
            .as_ref()?
            .classifiers
            .as_ref()?
            .get(classifier)?;
        artifact.clone().with_derived_path(|| {
            let (coordinate, extension) = self.name.split_once('@').unwrap_or((&self.name, "jar"));
            maven_path(&format!("{coordinate}:{classifier}@{extension}"))
        })
    }

    /// Whether this library declares natives rather than Java classes.
    ///
    /// Legacy declarations can publish an empty placeholder jar alongside
    /// the native classifiers. Only the selected classifier carries files.
    pub fn is_native_only(&self) -> bool {
        let artifact = self
            .downloads
            .as_ref()
            .and_then(|downloads| downloads.artifact.as_ref());
        let has_java_jar =
            artifact.is_some_and(|jar| self.natives.is_none() || !jar.is_empty_zip());
        !has_java_jar
            && (self.natives.is_some()
                || self
                    .downloads
                    .as_ref()
                    .and_then(|downloads| downloads.classifiers.as_ref())
                    .is_some_and(|classifiers| {
                        classifiers.keys().any(|key| key.starts_with("native"))
                    }))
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

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: Option<std::collections::BTreeMap<String, Artifact>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Artifact {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sha1_alternatives: Vec<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub url: Option<String>,
}

impl Artifact {
    fn is_empty_zip(&self) -> bool {
        self.size == Some(EMPTY_ZIP_SIZE)
            && self
                .sha1
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(EMPTY_ZIP_SHA1))
            && self.sha1_alternatives.is_empty()
    }

    fn with_derived_path(mut self, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<Self> {
        if self.path.is_empty() {
            self.path = fallback()?.to_str()?.replace('\\', "/");
        }
        Some(self)
    }
}
