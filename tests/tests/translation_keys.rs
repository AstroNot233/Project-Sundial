// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Guards the gap the catalog-parity test cannot see: a message key the frontend
//! asks for must exist in the source catalog.
//!
//! The scan parses every Rust file under `frontend/app/src` with the TypeScript
//! compiler's Rust counterpart, `syn`, and collects string literals whose shape
//! is a message key (`lowercase.segments`, dot separated, hyphens allowed). Each
//! one must be a key in `shared/i18n/locales/en-US.json` or a known UI-admission
//! key listed below.
//!
//! Blind spots, stated rather than hidden:
//! - A key assembled at runtime (`format!`, string concatenation) is not a
//!   literal and cannot be resolved here.
//! - A key read from data, configuration or a protocol payload is not scanned.
//! - The scan is literal-only: it does not follow values through variables,
//!   because a match anywhere in the sources is what matters, not which call
//!   the literal reaches.
//!
//! The UI-admission keys are identifiers for scheduler slots and setting
//! submissions, not messages. They share the dotted shape, so they are listed
//! explicitly and checked for staleness.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use syn::Lit;
use syn::visit::Visit;

const WORKSPACE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const FRONTEND_SOURCES: &str = "frontend/app/src";
const SOURCE_CATALOG: &str = "shared/i18n/locales/en-US.json";

/// Key-shaped literals that are scheduler or settings identifiers, not
/// messages. `com.axolotl.axlauncher` is the application id. The rest are
/// `UiKey` admission keys passed to `submit_settings`.
const UI_ADMISSION_KEYS: [&str; 11] = [
    "com.axolotl.axlauncher",
    "settings.doh",
    "settings.download-source.files",
    "settings.download-source.maven-central",
    "settings.download-source.metadata",
    "settings.downloads",
    "settings.environment",
    "settings.fallen-proxy",
    "settings.global-heap",
    "settings.launcher-language",
    "settings.minecraft-roots",
];

/// A parsed string literal with the file that holds it.
struct Literal {
    value: String,
    file: PathBuf,
    line: usize,
}

#[test]
fn every_message_key_literal_exists_in_the_source_catalog() {
    let catalog = source_catalog();
    let literals = frontend_literals();
    let found = literals
        .iter()
        .filter(|literal| is_message_key(&literal.value))
        .collect::<Vec<_>>();
    assert!(
        found.len() > 100,
        "scanned only {} message-key literals; the path logic is wrong",
        found.len()
    );

    let missing = found
        .iter()
        .filter(|literal| {
            !catalog.contains(&literal.value)
                && !UI_ADMISSION_KEYS.contains(&literal.value.as_str())
        })
        .map(|literal| {
            format!(
                "{}:{}: {}",
                literal.file.display(),
                literal.line,
                literal.value
            )
        })
        .collect::<Vec<_>>();
    assert!(
        missing.is_empty(),
        "message keys absent from {SOURCE_CATALOG}:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_ui_admission_key_exceptions_are_not_stale() {
    let literals = frontend_literals();
    let present = literals
        .iter()
        .map(|literal| literal.value.as_str())
        .collect::<BTreeSet<_>>();
    let stale = UI_ADMISSION_KEYS
        .into_iter()
        .filter(|key| !present.contains(key))
        .collect::<Vec<_>>();
    assert!(
        stale.is_empty(),
        "these UI-admission keys no longer appear in {FRONTEND_SOURCES}:\n{}",
        stale.join("\n")
    );
}

fn source_catalog() -> BTreeSet<String> {
    let path = Path::new(WORKSPACE_ROOT).join(SOURCE_CATALOG);
    let bytes = fs::read(&path).expect("read the source catalog");
    let catalog: std::collections::BTreeMap<String, String> =
        serde_json::from_slice(&bytes).expect("parse the source catalog");
    catalog.into_keys().collect()
}

fn frontend_literals() -> Vec<Literal> {
    let root = Path::new(WORKSPACE_ROOT).join(FRONTEND_SOURCES);
    assert!(
        root.is_dir(),
        "frontend source root missing: {}",
        root.display()
    );
    let mut literals = Vec::new();
    for file in rust_files(&root) {
        collect_file(&file, &mut literals);
    }
    literals
}

fn rust_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return found;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == "target" || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            found.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    found
}

fn collect_file(path: &Path, literals: &mut Vec<Literal>) {
    let text = fs::read_to_string(path).expect("read a frontend source file");
    let file = syn::parse_file(&text).expect("parse a frontend source file");
    let mut visitor = LiteralVisitor {
        file: path.to_path_buf(),
        literals,
    };
    visitor.visit_file(&file);
}

struct LiteralVisitor<'a> {
    file: PathBuf,
    literals: &'a mut Vec<Literal>,
}

impl Visit<'_> for LiteralVisitor<'_> {
    fn visit_attribute(&mut self, attribute: &syn::Attribute) {
        // `#[path = "..."]` names a module file, never a message. Visiting it
        // would collect `batch.rs` and similar as if they were keys.
        if attribute.path().is_ident("path") {
            return;
        }
        syn::visit::visit_attribute(self, attribute);
    }

    fn visit_lit(&mut self, literal: &Lit) {
        if let Lit::Str(text) = literal {
            self.literals.push(Literal {
                value: text.value(),
                file: self.file.clone(),
                line: text.span().start().line,
            });
        }
    }
}

/// Whether `value` has the dotted all-lowercase shape of a message key.
fn is_message_key(value: &str) -> bool {
    let mut segments = value.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    if !segment(first) || segments.clone().count() == 0 {
        return false;
    }
    segments.all(segment)
}

fn segment(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
