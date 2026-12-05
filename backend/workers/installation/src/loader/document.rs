// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::borrow::Cow;

use axlauncher_spi::LoaderProfile;
use serde_json::{Map, Value};

/// The launch document Axolotl composes before flattening an inherited profile.
pub fn axolotl_document(profile: &LoaderProfile) -> Result<Cow<'_, [u8]>, serde_json::Error> {
    let Some(recipe) = &profile.installer_recipe else {
        return Ok(Cow::Borrowed(&profile.document));
    };
    let recipe: Value = serde_json::from_slice(recipe)?;
    let mut document: Map<String, Value> = serde_json::from_slice(&profile.document)?;
    document.insert("id".into(), Value::String(profile.version_id.clone()));
    fold_processors(&mut document, &recipe);
    fold_libraries(&mut document, &recipe);
    fold_data(&mut document, &recipe);
    serde_json::to_vec(&document).map(Cow::Owned)
}

/// The installer's processors are appended to Axolotl's profile.
fn fold_processors(object: &mut Map<String, Value>, install: &Value) {
    let processors = install.get("processors").cloned().unwrap_or(Value::Null);
    let empty = processors.as_array().is_none_or(Vec::is_empty);
    if !empty {
        object.insert("processors".into(), processors);
    }
}

/// Appends the installer's tools to the profile's libraries.
///
/// They are not game libraries: the processors run them, so they must be on
/// disk but never on the game's classpath. A library the profile already names
/// is left as the profile stated it.
fn fold_libraries(object: &mut Map<String, Value>, install: &Value) {
    let Some(tools) = install.get("libraries").and_then(Value::as_array) else {
        return;
    };
    let mut libraries = object
        .get("libraries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let named: Vec<String> = libraries
        .iter()
        .filter_map(|library| library.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();

    for tool in tools {
        let Some(name) = tool.get("name").and_then(Value::as_str) else {
            continue;
        };
        if named.iter().any(|named| named == name) {
            continue;
        }
        let mut tool = tool.clone();
        if let Some(fields) = tool.as_object_mut() {
            fields.insert("include_in_classpath".into(), Value::Bool(false));
        }
        libraries.push(tool);
    }
    object.insert("libraries".into(), Value::Array(libraries));
}

fn fold_data(object: &mut Map<String, Value>, recipe: &Value) {
    let Some(entries) = recipe.get("data").and_then(Value::as_object) else {
        return;
    };
    let mut data = object
        .get("data")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    data.extend(entries.clone());
    if !data.is_empty() {
        object.insert("data".into(), Value::Object(data));
    }
}
