use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Layers, RunMode};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const ROOTS_VERSION: u16 = 2;

/// The resolved roots captured for one worker request.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DataRoots {
    version: u16,
    mode: WireRunMode,
    #[serde(with = "crate::path")]
    global: PathBuf,
    #[serde(with = "crate::path")]
    device_user: PathBuf,
    #[serde(with = "crate::path")]
    archive: PathBuf,
    account: Option<WirePath>,
}

#[derive(Deserialize, Serialize)]
struct WirePath(#[serde(with = "crate::path")] PathBuf);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum WireRunMode {
    Installed,
    Portable,
}

impl From<WireRunMode> for RunMode {
    fn from(mode: WireRunMode) -> Self {
        match mode {
            WireRunMode::Installed => Self::Installed,
            WireRunMode::Portable => Self::Portable,
        }
    }
}

impl DataRoots {
    pub(crate) fn capture(data: &DataDir) -> Self {
        let layers = data.layers();
        Self {
            version: ROOTS_VERSION,
            mode: match data.run_mode() {
                RunMode::Installed => WireRunMode::Installed,
                RunMode::Portable => WireRunMode::Portable,
            },
            global: layers.global().to_path_buf(),
            device_user: layers.device_user().to_path_buf(),
            archive: layers.archive().to_path_buf(),
            account: layers.account().map(|path| WirePath(path.to_path_buf())),
        }
    }

    pub(crate) fn rebuild(self) -> io::Result<DataDir> {
        if self.version != ROOTS_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported worker data roots version.",
            ));
        }
        let layers = Layers::new(
            self.global,
            self.device_user,
            self.archive,
            self.account.map(|path| path.0),
        );
        DataDir::from_resolved_roots(layers, self.mode.into())
    }

    pub(crate) fn matches(&self, data: &DataDir) -> bool {
        let layers = data.layers();
        self.version == ROOTS_VERSION
            && RunMode::from(self.mode) == data.run_mode()
            && self.global == layers.global()
            && self.device_user == layers.device_user()
            && self.archive == layers.archive()
            && self.account.as_ref().map(|path| path.0.as_path()) == layers.account()
    }
}

#[cfg(unix)]
pub(crate) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().serialize(serializer)
}

#[cfg(unix)]
pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
    use std::os::unix::ffi::OsStringExt;
    Vec::<u8>::deserialize(deserializer).map(|path| std::ffi::OsString::from_vec(path).into())
}

#[cfg(windows)]
pub(crate) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .collect::<Vec<_>>()
        .serialize(serializer)
}

#[cfg(windows)]
pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
    use std::os::windows::ffi::OsStringExt;
    Vec::<u16>::deserialize(deserializer).map(|path| std::ffi::OsString::from_wide(&path).into())
}

#[cfg(test)]
#[path = "../../../../tests/backend/workers/host/src/path.rs"]
mod tests;
