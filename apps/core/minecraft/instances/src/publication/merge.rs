// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;

use serde_json::{Map, Value};

pub(super) fn version_document(
    vanilla: &[u8],
    loader: Option<&[u8]>,
    name: &str,
    base: &str,
) -> serde_json::Result<Vec<u8>> {
    let mut document: Map<String, Value> = serde_json::from_slice(vanilla)?;
    let Some(loader) = loader else {
        if name == base {
            return Ok(vanilla.to_vec());
        }
        document.insert("id".into(), name.into());
        return serde_json::to_vec_pretty(&document);
    };
    let mut loader: Map<String, Value> = serde_json::from_slice(loader)?;
    loader.shift_remove("releaseTime");
    loader.shift_remove("time");
    let arguments = flat_arguments([&document, &loader]);
    merge_object(&mut document, loader);
    if let Some(arguments) = arguments {
        document.insert("minecraftArguments".into(), arguments.into());
    }
    remove_old_lwjgl(&mut document);
    for key in ["inheritsFrom", "jar", "_comment_", "processors", "data"] {
        document.shift_remove(key);
    }
    document.insert("id".into(), name.into());
    document.insert("clientVersion".into(), base.into());
    serde_json::to_vec_pretty(&document)
}

fn merge_object(parent: &mut Map<String, Value>, child: Map<String, Value>) {
    for (key, value) in child {
        match (parent.get_mut(&key), value) {
            (Some(Value::Object(parent)), Value::Object(child)) => merge_object(parent, child),
            (Some(Value::Array(parent)), Value::Array(child)) => parent.extend(child),
            (_, value) => {
                parent.insert(key, value);
            }
        }
    }
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.13 vanilla and loader manifests declare game CLI options as a flat minecraftArguments string",
    remove_when = "Minecraft versions prior to 1.13 (17w43a) are dropped"
)]
fn flat_arguments(documents: [&Map<String, Value>; 2]) -> Option<String> {
    let arguments =
        documents.map(|document| document.get("minecraftArguments").and_then(Value::as_str));
    match arguments {
        [None, None] => None,
        [Some(only), None] | [None, Some(only)] => Some(only.to_owned()),
        [Some(base), Some(loader)] => Some(merge_flat_arguments(base, loader)),
    }
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.13 vanilla and loader manifests declare game CLI options as a flat minecraftArguments string",
    remove_when = "Minecraft versions prior to 1.13 (17w43a) are dropped"
)]
fn merge_flat_arguments(base: &str, loader: &str) -> String {
    let mut seen = HashSet::new();
    let mut combined = String::new();
    for argument in [base, loader].into_iter().flat_map(legacy_arguments) {
        if !seen.insert(argument.clone()) {
            continue;
        }
        if !combined.is_empty() {
            combined.push(' ');
        }
        combined.push_str(&argument);
    }
    combined
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.13 vanilla and loader manifests declare game CLI options as a flat minecraftArguments string",
    remove_when = "Minecraft versions prior to 1.13 (17w43a) are dropped"
)]
fn legacy_arguments(input: &str) -> impl Iterator<Item = String> + '_ {
    let mut tokens = input.split_whitespace().peekable();
    std::iter::from_fn(move || {
        let argument = tokens.next()?;
        if argument.starts_with('-')
            && !argument.contains('=')
            && let Some(value) = tokens.next_if(|next| !next.starts_with('-'))
        {
            return Some(format!("{argument} {value}"));
        }
        Some(argument.to_owned())
    })
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.13 vanilla manifests declare LWJGL 2 libraries that conflict when a loader profile upgrades the game to LWJGL 3",
    remove_when = "Minecraft versions prior to 1.13 (LWJGL 2 manifests) are dropped"
)]
fn remove_old_lwjgl(document: &mut Map<String, Value>) {
    let Some(libraries) = document.get_mut("libraries").and_then(Value::as_array_mut) else {
        return;
    };
    if libraries
        .iter()
        .any(|library| lwjgl_major(library) == Some("3"))
    {
        libraries.retain(|library| lwjgl_major(library) != Some("2"));
    }
}

#[axlauncher_attributes::compat(
    reason = "Pre-1.13 LWJGL 2 artifacts use group org.lwjgl.lwjgl whereas LWJGL 3 uses org.lwjgl",
    remove_when = "Minecraft versions prior to 1.13 (LWJGL 2 manifests) are dropped"
)]
fn lwjgl_major(library: &Value) -> Option<&str> {
    let mut parts = library.get("name")?.as_str()?.split(':');
    let group = parts.next()?;
    if !matches!(group, "org.lwjgl" | "org.lwjgl.lwjgl") {
        return None;
    }
    parts.next()?;
    parts.next()?.split('.').next()
}
