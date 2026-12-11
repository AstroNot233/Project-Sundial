// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Child processes whose descendants are stopped together with them.
//!
//! Installer processors run Java tools that may start their own children. The
//! whole tree must be gone before the caller releases the files it writes, so
//! a contained child is killed as a group when it is cancelled or dropped.

use std::io;
use std::process::{Child, ChildStderr, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
#[path = "contained/windows.rs"]
mod platform;
#[cfg(unix)]
#[path = "contained/unix.rs"]
mod platform;

/// How often a stop polls for the last process in the tree.
const DRAIN_POLL: Duration = Duration::from_millis(20);
/// A killed tree that is still alive after this long is reported as an error.
const DRAIN_LIMIT: Duration = Duration::from_secs(10);

/// A spawned child and every process it starts, stopped as one group.
pub struct ContainedChild {
    child: Child,
    tree: platform::Tree,
    signalled: bool,
    stopped: bool,
}

impl ContainedChild {
    /// Starts `command` in a private process group or job.
    ///
    /// A child that cannot be contained is killed instead of left running.
    pub fn spawn(mut command: Command) -> io::Result<Self> {
        platform::isolate(&mut command);
        let mut tree = platform::Tree::new()?;
        let mut child = command.spawn()?;
        if let Err(error) = tree.attach(&child) {
            stop_uncontained(&mut child);
            return Err(error);
        }
        Ok(Self {
            child,
            tree,
            signalled: false,
            stopped: false,
        })
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        #[cfg(unix)]
        if !self.signalled && !self.tree.leader_exited()? {
            return Ok(None);
        }
        // Keep the leader waitable until the last group signal is sent.
        #[cfg(unix)]
        if !self.signalled {
            self.terminate()?;
        }
        self.child.try_wait()
    }

    /// Kills every process in the tree and blocks until none remains.
    ///
    /// Call it after a normal exit too, so no descendant outlives the child.
    pub fn stop_tree(&mut self) -> io::Result<()> {
        if !self.stopped {
            self.terminate()?;
            drain_within(DRAIN_LIMIT, || self.drained())?;
            self.stopped = true;
        }
        Ok(())
    }

    fn terminate(&mut self) -> io::Result<()> {
        if !self.signalled {
            self.tree.terminate()?;
            self.signalled = true;
        }
        Ok(())
    }

    fn drained(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_some() && self.tree.is_empty()?)
    }
}

/// Polls until `drained` reports an empty tree or `limit` passes.
fn drain_within(limit: Duration, mut drained: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let deadline = Instant::now() + limit;
    while !drained()? {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "a contained process tree did not exit",
            ));
        }
        thread::sleep(DRAIN_POLL);
    }
    Ok(())
}

fn stop_uncontained(child: &mut Child) {
    if let Err(error) = child.kill() {
        tracing::warn!(%error, "could not stop an uncontained child");
    }
    if let Err(error) = child.wait() {
        tracing::warn!(%error, "could not reap the child after stopping it");
    }
}

impl Drop for ContainedChild {
    fn drop(&mut self) {
        if self.stopped {
            return;
        }
        if let Err(error) = self.stop_tree() {
            tracing::warn!(%error, "could not drain a contained process tree");
            stop_uncontained(&mut self.child);
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/launch/src/process/contained.rs"]
mod tests;
