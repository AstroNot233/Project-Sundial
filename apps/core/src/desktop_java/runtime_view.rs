use std::path::{Path, PathBuf};

use axlauncher_launch::JavaRuntime;

/// A display projection of a validated Java installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntimeView {
    executable: PathBuf,
    major: u32,
    version: String,
    architecture: Option<String>,
}

impl JavaRuntimeView {
    pub fn path(&self) -> &Path {
        &self.executable
    }

    pub fn major(&self) -> u32 {
        self.major
    }

    pub fn full_version(&self) -> &str {
        &self.version
    }

    pub fn architecture(&self) -> Option<&str> {
        self.architecture.as_deref()
    }
}

impl From<JavaRuntime> for JavaRuntimeView {
    fn from(runtime: JavaRuntime) -> Self {
        Self {
            executable: runtime.path().to_owned(),
            major: runtime.major(),
            version: runtime.full_version().to_owned(),
            architecture: runtime.architecture().map(str::to_owned),
        }
    }
}
