// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Every nameable file below a pinned diagnostic directory.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use super::DiagnosticDirectory;

impl DiagnosticDirectory {
    /// Every regular file below the directory, by slash-separated relative name.
    pub fn walk(&self) -> io::Result<InstanceTree> {
        let mut tree = InstanceTree::default();
        self.walk_into("", 0, &mut tree)?;
        tree.files
            .sort_unstable_by(|left, right| left.path.cmp(&right.path));
        Ok(tree)
    }

    fn walk_into(&self, prefix: &str, depth: usize, tree: &mut InstanceTree) -> io::Result<()> {
        for name in self.names()? {
            self.walk_entry(name?, prefix, depth, tree)?;
        }
        Ok(())
    }

    fn walk_entry(
        &self,
        name: OsString,
        prefix: &str,
        depth: usize,
        tree: &mut InstanceTree,
    ) -> io::Result<()> {
        let Some(text) = portable_name(&name, depth) else {
            tree.skipped += 1;
            return Ok(());
        };
        let relative = join_segment(prefix, text);
        match self.directory(Path::new(text)) {
            Ok(child) => child.walk_into(&relative, depth + 1, tree),
            Err(_) => {
                record_file(self, text, &relative, tree);
                Ok(())
            }
        }
    }
}

fn portable_name(name: &std::ffi::OsStr, depth: usize) -> Option<&str> {
    (depth < MAX_TREE_DEPTH)
        .then(|| name.to_str())
        .flatten()
        .filter(|text| tree_segment(text))
}

fn join_segment(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

fn record_file(
    directory: &DiagnosticDirectory,
    name: &str,
    relative: &str,
    tree: &mut InstanceTree,
) {
    let metadata = directory
        .file(Path::new(name))
        .and_then(|file| file.metadata());
    match metadata {
        Ok(metadata) => tree.files.push(TreeFile {
            path: relative.to_owned(),
            size: metadata.len(),
            modified: metadata.modified().ok(),
        }),
        Err(_) => tree.skipped += 1,
    }
}

/// Every file below a pinned directory that a pack can name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct InstanceTree {
    pub files: Vec<TreeFile>,
    /// Linked, special, unnamed or too deeply nested entries.
    pub skipped: usize,
}

/// One regular file a walk found, with the metadata a content cache stamp compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    /// The slash-separated name relative to the walked directory.
    pub path: String,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
}

const MAX_TREE_DEPTH: usize = 64;

fn tree_segment(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(char::is_control)
}
