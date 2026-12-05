// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Guards the compatibility boundaries in AGENTS.md for foreign launcher data
//! and tracked compatibility branches.
//!
//! Converting another launcher's installed data belongs to a separate tool, so a module
//! or file named for compatibility, legacy data, migration, importing or
//! conversion is a signal the rule was broken. Where a compatibility branch is
//! legitimately retained inside a crate, it must carry
//! `#[compat(reason = "...", remove_when = "...")]`.

#[path = "../shared/attributes/auditor.rs"]
mod auditor;
#[path = "../shared/attributes/rules.rs"]
mod rules;

use std::fs;
use std::path::{Path, PathBuf};

use auditor::audit_snippet;

const WORKSPACE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const SOURCE_ROOTS: [&str; 6] = [
    "backend",
    "frontend",
    "host/linux",
    "host/macos",
    "host/windows",
    "shared",
];
const PRODUCTION_ROOTS: [&str; 5] = ["backend", "frontend", "host", "shared", "tools"];

/// Name fragments that appear only when a foreign format is read or converted
/// inside this codebase.
const FORBIDDEN_STEMS: [&str; 5] = ["compat", "legacy", "migrat", "importer", "converter"];

#[test]
fn no_compatibility_layer_is_built_in() {
    let root = Path::new(WORKSPACE_ROOT);
    let mut scanned = 0;
    let mut offenders = Vec::new();

    for name in SOURCE_ROOTS {
        let directory = root.join(name);
        assert!(
            directory.is_dir(),
            "source root missing: {}",
            directory.display()
        );
        let (count, found) = scan(&directory, root);
        scanned += count;
        offenders.extend(found);
    }

    assert!(scanned > 0, "scanned no files; the path logic is wrong");
    assert!(
        offenders.is_empty(),
        "files named for another launcher's format belong in a separate tool:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn compatibility_branches_are_explicitly_marked_and_scoped() {
    let root = Path::new(WORKSPACE_ROOT);
    let mut offences = Vec::new();
    let mut scanned = 0usize;

    for directory in PRODUCTION_ROOTS {
        for path in rust_files(&root.join(directory)) {
            scanned += 1;
            check_compat_path(root, &path, false, &mut offences);
        }
    }
    for path in rust_files(&root.join("tests")) {
        check_compat_path(root, &path, true, &mut offences);
    }

    assert!(scanned > 0, "scanned no production Rust files");
    assert!(
        offences.is_empty(),
        "compatibility attribute policy violations:\n{}",
        offences.join("\n")
    );
}

#[test]
fn detects_unmarked_serde_alias_schema_ranges_and_legacy_items() {
    let unmarked_alias = r#"
        #[derive(Deserialize)]
        struct Config {
            #[serde(alias = "old_name")]
            current_name: String,
        }
    "#;
    assert!(!audit_snippet("fixture.rs", unmarked_alias, false).is_empty());

    let unmarked_schema = r#"
        fn decode(schema: Schema) -> Result<Data, Error> {
            match schema.schema_version {
                SCHEMA_VERSION => Ok(Data),
                1..SCHEMA_VERSION => Ok(Data),
                _ => Err(Error),
            }
        }
    "#;
    assert!(!audit_snippet("fixture.rs", unmarked_schema, false).is_empty());

    let unmarked_fn = "fn legacy_parser() {}";
    assert!(!audit_snippet("fixture.rs", unmarked_fn, false).is_empty());

    let renamed_macro = "use axlauncher_attributes::compat as hidden_marker;";
    assert!(!audit_snippet("fixture.rs", renamed_macro, false).is_empty());

    let file_mod = r#"#[compat(reason = "File module", remove_when = "Schema 2")] mod sub;"#;
    assert!(!audit_snippet("fixture.rs", file_mod, false).is_empty());
}

#[test]
fn ignores_domain_compatibility_vocabulary_and_accepts_marked_items() {
    let domain_code = r#"
        enum CandidateScope {
            Compatible,
            Incompatible,
        }
        fn compatible_ids(folder: &str) -> bool {
            !folder.is_empty()
        }
        #[axlauncher_attributes::compat_scope]
        #[derive(Deserialize)]
        struct Config {
            #[compat(reason = "Old key", remove_when = "Schema 2")]
            #[serde(alias = "old_name")]
            current_name: String,
        }
    "#;
    assert_eq!(
        audit_snippet("fixture.rs", domain_code, false),
        Vec::<String>::new()
    );
}

#[test]
fn attribute_macros_expand_on_items_fields_variants_and_match_arms() {
    #[axlauncher_attributes::compat(reason = "Smoke item", remove_when = "Never", issue = "AXL-1")]
    fn legacy_helper() -> u32 {
        1
    }

    #[axlauncher_attributes::compat_scope]
    #[derive(serde::Deserialize)]
    struct SmokeConfig {
        #[compat(reason = "Smoke alias", remove_when = "Schema 2")]
        #[serde(alias = "old")]
        value: u32,
    }

    #[axlauncher_attributes::compat_scope]
    enum SmokeChoice {
        #[compat(reason = "Smoke variant", remove_when = "Schema 2")]
        Legacy(u32),
        Current {
            #[compat(reason = "Smoke struct-variant field", remove_when = "Schema 2")]
            alternate: u32,
        },
    }

    #[axlauncher_attributes::compat_scope]
    fn evaluate(choice: SmokeChoice) -> u32 {
        let untouched = stringify!(#[compat(reason = "", remove_when = "")]);
        assert!(untouched.contains("compat"));
        match choice {
            #[compat(reason = "Smoke match arm", remove_when = "Schema 2")]
            SmokeChoice::Legacy(number) => number + legacy_helper(),
            SmokeChoice::Current { alternate } => alternate,
        }
    }

    let parsed: SmokeConfig = serde_json::from_str(r#"{"old": 4}"#).expect("alias deserializes");
    assert_eq!(evaluate(SmokeChoice::Legacy(parsed.value)), 5);
    assert_eq!(evaluate(SmokeChoice::Current { alternate: 7 }), 7);
}

/// Files under `directory` and the ones whose name suggests a compatibility
/// layer.
fn scan(directory: &Path, root: &Path) -> (usize, Vec<String>) {
    let paths = entries(directory);
    let offenders = paths
        .iter()
        .filter_map(|path| forbidden_name(path, root))
        .collect();
    (paths.len(), offenders)
}

fn entries(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(listing) = fs::read_dir(root) else {
        return found;
    };
    for entry in listing.flatten() {
        if matches!(
            entry.file_name().to_str(),
            Some("node_modules" | "target" | ".git")
        ) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            found.extend(entries(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn forbidden_name(path: &Path, root: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let lowered = relative.to_string_lossy().to_lowercase();
    FORBIDDEN_STEMS
        .iter()
        .find(|stem| lowered.contains(**stem))
        .map(|stem| format!("{} ({stem})", relative.display()))
}

fn rust_files(root: &Path) -> Vec<PathBuf> {
    entries(root)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect()
}

fn check_compat_path(root: &Path, path: &Path, in_tests: bool, offences: &mut Vec<String>) {
    let relative = path
        .strip_prefix(root)
        .expect("workspace file")
        .to_string_lossy()
        .replace('\\', "/");
    let source = fs::read_to_string(path).expect("read Rust source");
    offences.extend(audit_snippet(&relative, &source, in_tests));
}
