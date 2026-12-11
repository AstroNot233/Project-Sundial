// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use rustix::process::{Pid, Signal, getpgid, kill_process_group};
use std::{io, process::Child};

pub(crate) struct Tree {
    leader: Option<Pid>,
}
impl Tree {
    pub(in crate::process) fn new() -> io::Result<Self> {
        Ok(Self { leader: None })
    }
    pub(in crate::process) fn attach(&mut self, child: &Child) -> io::Result<()> {
        self.leader = Pid::from_raw(child.id() as i32);
        Ok(())
    }
    pub(in crate::process) fn poll_exit(
        &self,
        child: &mut Child,
        stopped: bool,
    ) -> io::Result<Option<std::process::ExitStatus>> {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        let Some(leader) = self.leader else {
            return child.try_wait();
        };
        let exited = waitid(
            WaitId::Pid(leader),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )?;
        if exited.is_none() {
            return Ok(None);
        }
        // Keep the leader waitable until its stopped process group is terminated.
        if stopped {
            self.signal(Signal::KILL)?;
        }
        child.try_wait()
    }
    pub(in crate::process) fn process_ids(&self, child: &Child) -> io::Result<Vec<u32>> {
        Ok(vec![child.id()])
    }
    pub(in crate::process) fn interrupt(&self) -> io::Result<()> {
        self.signal(Signal::TERM)
    }
    pub(in crate::process) fn terminate(&self, _child: &mut Child) -> io::Result<()> {
        self.signal(Signal::KILL)
    }
    fn signal(&self, signal: Signal) -> io::Result<()> {
        let Some(leader) = self.leader else {
            return Ok(());
        };
        match getpgid(Some(leader)) {
            Ok(group) if group == leader => kill_process_group(group, signal).map_err(Into::into),
            Err(rustix::io::Errno::SRCH) | Ok(_) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}
