// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Exclusive ownership of runtime provisioning until placement settles.

use std::{fs::File, future::Future, path::Path};

use super::RuntimeError;

/// Controls the lock lifetime across runtime downloads and placement.
pub trait RuntimeLock {
    type Guard;

    fn release(&self, guard: Self::Guard) -> Result<(), RuntimeError> {
        drop(guard);
        Ok(())
    }

    fn hold(&self, directory: &Path) -> impl Future<Output = Result<Self::Guard, RuntimeError>>;
}

/// Acquires the runtime lock directly in a standalone tool.
pub struct LocalRuntimeLock;

impl RuntimeLock for LocalRuntimeLock {
    type Guard = File;

    async fn hold(&self, directory: &Path) -> Result<Self::Guard, RuntimeError> {
        axlauncher_worker::installation::lock_runtime(directory)
            .await
            .map_err(|source| RuntimeError::Write {
                path: directory.to_owned(),
                source,
            })
    }
}
