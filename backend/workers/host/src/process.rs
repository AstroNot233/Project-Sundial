//! Process lifecycle for embedded workers.

use std::io;
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout};

use crate::Image;

pub(super) struct Process {
    child: Child,
}

impl Process {
    pub fn start(
        image: Image,
        executable: &Path,
        path: &Path,
        logs: &Path,
    ) -> io::Result<(Self, io::Result<()>)> {
        let child = image.spawn(executable, path, logs)?;
        Ok((Self { child }, Ok(())))
    }

    /// Only a confirmed exit releases the process's image or any writer lock.
    pub fn poll_exit(&mut self, deadline_expired: bool) -> io::Result<bool> {
        single_exit(&mut self.child, deadline_expired)
    }

    pub fn open_pipes(&mut self) -> (ChildStdin, ChildStdout, ChildStderr) {
        let input = self.child.stdin.take().expect("piped worker input");
        let output = self.child.stdout.take().expect("piped worker output");
        let diagnostics = self.child.stderr.take().expect("piped worker diagnostics");
        (input, output, diagnostics)
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }
}

fn single_exit(child: &mut Child, stop: bool) -> io::Result<bool> {
    if child.try_wait()?.is_some() {
        return Ok(true);
    }
    if stop {
        child.kill()?;
    }
    Ok(false)
}
