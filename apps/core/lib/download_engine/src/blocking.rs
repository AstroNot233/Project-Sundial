// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::sync::Arc;

use tokio::sync::{Mutex, oneshot};

tokio::task_local! {
    static ACTIVE_DISK_WORK: Arc<Mutex<()>>;
}

pub(crate) async fn until_cancelled<T>(
    work: impl Future<Output = T>,
    cancelled: impl Future<Output = ()>,
) -> Option<T> {
    let disk = Arc::new(Mutex::new(()));
    let result = tokio::select! {
        biased;
        () = cancelled => None,
        result = ACTIVE_DISK_WORK.scope(disk.clone(), work) => Some(result),
    };
    // The scoped future has been dropped. Wait for any submitted I/O and its
    // owned staging handles before reporting cancellation.
    drop(disk.lock().await);
    result
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    if let Ok(disk) = ACTIVE_DISK_WORK.try_with(Arc::clone) {
        return scoped_blocking(disk, work).await;
    }
    run_blocking(work).await
}

async fn scoped_blocking<T: Send + 'static>(
    disk: Arc<Mutex<()>>,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let guard = disk.lock_owned().await;
    let (send, receive) = oneshot::channel();
    run_blocking(move || {
        // If the waiter was dropped, discard its result before unlocking.
        drop(send.send(work()));
        drop(guard);
        Ok(())
    })
    .await?;
    receive.await.map_err(io::Error::other)?
}

async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => runtime
            .spawn_blocking(work)
            .await
            .map_err(io::Error::other)?,
        Err(_) => work(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/blocking.rs"]
mod tests;
