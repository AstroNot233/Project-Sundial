// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Expands Maven shorthand in loader profiles into explicit downloads.

use axlauncher_domain::maven;
use axlauncher_spi::{LoaderError, LoaderKind};
use serde_json::{Map, Value, json};

#[axlauncher_attributes::compat(
    reason = "Legacy Fabric profiles declare pre-1.19 natives with a Maven root URL instead of explicit downloads.classifiers",
    remove_when = "Legacy Fabric support is dropped or upstream profiles emit explicit classifier downloads"
)]
pub(super) fn fill_native_classifiers(
    kind: LoaderKind,
    bytes: Vec<u8>,
) -> Result<Vec<u8>, LoaderError> {
    let mut document: Value =
        serde_json::from_slice(&bytes).map_err(|error| LoaderError::Malformed {
            loader: kind,
            reason: format!("a profile that does not parse: {error}"),
        })?;
    let Some(libraries) = document.get_mut("libraries").and_then(Value::as_array_mut) else {
        return Ok(bytes);
    };
    for library in libraries.iter_mut().filter_map(Value::as_object_mut) {
        fill_library(kind, library)?;
    }
    serde_json::to_vec(&document).map_err(|error| LoaderError::Malformed {
        loader: kind,
        reason: format!("a profile that cannot be written: {error}"),
    })
}

#[axlauncher_attributes::compat(
    reason = "Legacy Fabric profiles declare pre-1.19 natives with a Maven root URL instead of explicit downloads.classifiers",
    remove_when = "Legacy Fabric support is dropped or upstream profiles emit explicit classifier downloads"
)]
fn fill_library(kind: LoaderKind, library: &mut Map<String, Value>) -> Result<(), LoaderError> {
    let (Some(name), Some(repository), Some(natives)) = (
        library.get("name").and_then(Value::as_str),
        library.get("url").and_then(Value::as_str),
        library.get("natives").and_then(Value::as_object),
    ) else {
        return Ok(());
    };
    if library.contains_key("downloads") {
        return Ok(());
    }
    let downloads = native_downloads(kind, name, repository, natives)?;
    // Clearing the Maven root prevents a plain JAR download for a library
    // that is published only with classifiers.
    library.remove("url");
    library.insert("downloads".into(), downloads);
    Ok(())
}

#[axlauncher_attributes::compat(
    reason = "Legacy Fabric and Forge v1 inline profiles declare pre-1.19 natives with ${arch} classifier maps instead of downloads.classifiers",
    remove_when = "Legacy Fabric and Forge v1 inline installer support are dropped"
)]
pub(super) fn native_downloads(
    kind: LoaderKind,
    name: &str,
    repository: &str,
    natives: &Map<String, Value>,
) -> Result<Value, LoaderError> {
    let mut classifiers = Map::new();
    let mut add_classifier = |classifier: String| {
        let artifact = artifact(kind, &format!("{name}:{classifier}"), repository)?;
        classifiers.insert(classifier, artifact);
        Ok::<(), LoaderError>(())
    };
    for classifier in natives.values().filter_map(Value::as_str) {
        add_classifier(classifier.replace("${arch}", "32"))?;
        if classifier.contains("${arch}") {
            add_classifier(classifier.replace("${arch}", "64"))?;
        }
    }
    Ok(json!({"classifiers": classifiers}))
}

pub(super) fn artifact(
    kind: LoaderKind,
    coordinate: &str,
    repository: &str,
) -> Result<Value, LoaderError> {
    let path = path(kind, coordinate)?;
    let repository = repository.trim_end_matches('/');
    Ok(json!({"path": path, "url": format!("{repository}/{path}")}))
}

pub(super) fn path(kind: LoaderKind, coordinate: &str) -> Result<String, LoaderError> {
    maven::path(coordinate)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .ok_or_else(|| LoaderError::Malformed {
            loader: kind,
            reason: format!("an invalid library coordinate {coordinate:?}"),
        })
}
