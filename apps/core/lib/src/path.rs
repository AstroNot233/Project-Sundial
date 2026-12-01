use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, DataPath, Directory};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The resolved roots captured for one worker request.
#[derive(Deserialize, Serialize)]
pub(crate) struct DataRoots {
    #[serde(with = "crate::path")]
    data: PathBuf,
    #[serde(with = "crate::path")]
    cache: PathBuf,
    #[serde(with = "crate::path")]
    workspace: PathBuf,
    #[serde(with = "crate::path")]
    temp: PathBuf,
}

impl DataRoots {
    pub(crate) fn capture(data: &DataDir) -> Self {
        Self {
            data: data.path(DataPath::Root).to_path_buf(),
            cache: data.path(DataPath::Cache).to_path_buf(),
            workspace: data.path(DataPath::Workspace).to_path_buf(),
            temp: data.path(DataPath::Temp).to_path_buf(),
        }
    }

    pub(crate) fn rebuild(self) -> io::Result<DataDir> {
        if [&self.data, &self.cache, &self.workspace, &self.temp]
            .iter()
            .any(|path| !path.is_absolute())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "A worker path is not absolute.",
            ));
        }
        let mut data = DataDir::isolated(self.data)?;
        data.set_directory(Directory::AppCache, Some(&self.cache))?;
        data.set_directory(Directory::Workspace, Some(&self.workspace))?;
        data.set_directory(Directory::AppTemp, Some(&self.temp))?;
        Ok(data)
    }

    pub(crate) fn matches(&self, data: &DataDir) -> bool {
        self.data == data.path(DataPath::Root)
            && self.cache == data.path(DataPath::Cache)
            && self.workspace == data.path(DataPath::Workspace)
            && self.temp == data.path(DataPath::Temp)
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
#[path = "../../../../tests/apps/core/lib/src/path.rs"]
mod tests;
