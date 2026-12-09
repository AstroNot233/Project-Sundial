// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use axlauncher_spi::JavaMode;

use crate::platform::{excluded_from_discovery, name, sibling};

use super::{application, release::JavaRelease};

/// A locally inspected Java installation identified by its executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntime {
    executable: PathBuf,
    full_version: String,
    version: JavaRelease,
    architecture: Option<String>,
    vendor: Option<String>,
}

impl JavaRuntime {
    /// Validates an automatic candidate before and after resolving its path.
    pub fn inspect_automatic(path: &Path) -> Option<Self> {
        if excluded_from_discovery(path) {
            return None;
        }
        let runtime = Self::inspect(path)?;
        (!excluded_from_discovery(runtime.path())).then_some(runtime)
    }

    /// Reads installation metadata without starting an executable.
    pub fn inspect(path: &Path) -> Option<Self> {
        let target = dunce::canonicalize(path).ok()?;
        let file = target.file_name()?.to_str()?;
        if ![name(JavaMode::Console), name(JavaMode::Windowed)]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(file))
        {
            return None;
        }
        let executable = sibling(&target, JavaMode::Console).unwrap_or(target);
        if !is_executable(&executable) {
            return None;
        }
        let release = read_release(&executable)?;
        let reported_version = property(&release, "JAVA_VERSION")?;
        let (full_version, version) = property(&release, "JAVA_RUNTIME_VERSION")
            .into_iter()
            .chain([reported_version])
            .find_map(|value| Some((value, JavaRelease::parse(value)?)))?;
        Some(Self {
            executable,
            full_version: full_version.to_owned(),
            version,
            architecture: property(&release, "OS_ARCH").map(str::to_owned),
            vendor: property(&release, "IMPLEMENTOR").map(str::to_owned),
        })
    }

    pub fn path(&self) -> &Path {
        &self.executable
    }

    pub fn major(&self) -> u32 {
        self.version.major()
    }

    pub fn vendor(&self) -> Option<&str> {
        self.vendor.as_deref()
    }

    pub fn full_version(&self) -> &str {
        &self.full_version
    }

    pub fn architecture(&self) -> Option<&str> {
        self.architecture.as_deref()
    }

    pub(crate) fn is_32_bit(&self) -> bool {
        self.architecture().is_some_and(|architecture| {
            [
                "x86", "i386", "i486", "i586", "i686", "arm", "arm32", "armv7", "armv7l", "ppc",
                "sparc", "mips", "mipsel", "riscv32",
            ]
            .iter()
            .any(|name| architecture.eq_ignore_ascii_case(name))
        })
    }

    /// Ranks a new per-major preference by host architecture, then application ownership and release.
    pub fn preferred_candidate(major: u32, runtimes: &[Self]) -> Option<&Self> {
        // Keep the original candidate order when all ranking keys tie.
        runtimes
            .iter()
            .rev()
            .filter(|runtime| runtime.major() == major)
            .max_by_key(|runtime| {
                (
                    runtime.architecture_rank(),
                    !application::owns_runtime(runtime.path()),
                    &runtime.version,
                )
            })
    }

    pub(super) fn compare_default(&self, other: &Self) -> Ordering {
        self.architecture_rank()
            .cmp(&other.architecture_rank())
            .then_with(|| self.version.cmp(&other.version))
    }

    fn architecture_rank(&self) -> u8 {
        match self.architecture() {
            Some(architecture) if is_native(architecture) => 2,
            None | Some("") => 1,
            Some(_) => 0,
        }
    }

    pub(super) fn executable(&self, mode: JavaMode) -> PathBuf {
        sibling(&self.executable, mode)
            .filter(|path| is_executable(path))
            .unwrap_or_else(|| self.executable.clone())
    }
}

fn is_native(architecture: &str) -> bool {
    let architecture = architecture.to_ascii_lowercase();
    let canonical = match architecture.as_str() {
        "amd64" | "x64" => "x86_64",
        "arm64" => "aarch64",
        "i386" | "i486" | "i586" | "i686" => "x86",
        "arm32" | "armv7" | "armv7l" => "arm",
        other => other,
    };
    canonical == std::env::consts::ARCH
}

fn read_release(executable: &Path) -> Option<String> {
    let home = executable.parent()?.parent()?;
    if let Ok(release) = fs::read_to_string(home.join("release")) {
        return Some(release);
    }
    fs::read_to_string(jdk8_parent_home(home)?.join("release")).ok()
}

#[axlauncher_attributes::compat(
    reason = "Pre-JEP 220 Java 8 JDKs place executables in jre/bin while keeping the release metadata file in the parent JDK root",
    remove_when = "Java 8 runtime support is dropped"
)]
fn jdk8_parent_home(home: &Path) -> Option<&Path> {
    (home.file_name()? == "jre")
        .then(|| home.parent())
        .flatten()
}

fn property<'a>(release: &'a str, name: &str) -> Option<&'a str> {
    release.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (name == key).then(|| value.trim().trim_matches('"'))
    })
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file()
}
