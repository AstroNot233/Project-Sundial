//! Enumerates system-wide Java candidates for the desktop discovery service.

use std::path::PathBuf;

use axlauncher_storage::java_search_roots;

mod scan;
#[cfg(windows)]
mod windows;

use scan::Scanner;

/// Every Java executable found in conventional and platform locations.
///
/// The walk is bounded by depth and reads only directory entries, so callers
/// run it on a blocking thread. The result is sorted and has no duplicates.
pub fn scan() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut emit = |path| paths.push(path);
    let mut scanner = Scanner::new(&mut emit);
    scanner.conventional_roots(java_search_roots());
    #[cfg(windows)]
    windows::scan(
        &mut scanner,
        axlauncher_storage::WindowsJavaPaths::discover(),
    );
    paths.sort();
    paths.dedup();
    paths
}
