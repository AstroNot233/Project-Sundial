//! Resolved launcher directories, managed file locations and their locks.

#![forbid(unsafe_code)]

mod documents;
mod file_lock;
mod game_dir;
mod instance_paths;
mod minecraft;
mod paths;
pub mod portable;
pub mod startup;

pub use documents::{DirectoryDocument, Document, ManagedFile};
pub use file_lock::{ContentWriterLock, LockError};
pub use game_dir::{AssetPath, GameAccess, GameDir, GameLayout, VersionPath};
pub use instance_paths::{PROFILE_LOCK_PREFIX, STAGING_PREFIX, stage_instance};
pub use paths::{DataDir, DataPath, Directory, RunMode, ScratchSpace, WorkerLibrary};
pub mod processor_marker;
