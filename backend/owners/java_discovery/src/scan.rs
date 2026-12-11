use std::fs;
use std::path::{Path, PathBuf};

use axlauncher_launch::java_paths::{bundle_home, executable_in_home, managed_executable};
use axlauncher_launch::{JavaMode, JavaRuntime};

#[cfg(windows)]
use axlauncher_launch::java_paths::excluded_from_discovery;

// Mojang uses a component/platform/component layout under its runtime root.
const SEARCH_DEPTH: u8 = 3;

pub(super) struct Scanner<'scan> {
    emit: &'scan mut dyn FnMut(PathBuf),
}

impl<'scan> Scanner<'scan> {
    pub(super) fn new(emit: &'scan mut dyn FnMut(PathBuf)) -> Self {
        Self { emit }
    }

    pub(super) fn candidate(&mut self, path: PathBuf) {
        (self.emit)(path);
    }

    pub(super) fn conventional_roots(&mut self, roots: impl IntoIterator<Item = PathBuf>) {
        for root in roots {
            self.conventional(&root, SEARCH_DEPTH);
        }
    }

    fn conventional(&mut self, root: &Path, depth: u8) {
        #[cfg(windows)]
        if excluded_from_discovery(root)
            || dunce::canonicalize(root).is_ok_and(|path| excluded_from_discovery(&path))
        {
            return;
        }
        if let Some(path) = conventional_executable(root) {
            return self.candidate(path);
        }
        if depth == 0 {
            return;
        }
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let next_depth = match entry.file_type() {
                Ok(kind) if kind.is_dir() => depth - 1,
                Ok(kind) if kind.is_symlink() => 0,
                _ => continue,
            };
            self.conventional(&entry.path(), next_depth);
        }
    }
}

fn conventional_executable(root: &Path) -> Option<PathBuf> {
    [
        managed_executable(root, JavaMode::Console),
        executable_in_home(&bundle_home(root), JavaMode::Console),
    ]
    .into_iter()
    .flatten()
    .find(|path| JavaRuntime::inspect_automatic(path).is_some())
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/java_discovery/src/scan.rs"]
pub(super) mod tests;
