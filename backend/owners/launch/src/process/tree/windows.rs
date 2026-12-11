// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList,
    QueryInformationJobObject, TerminateJobObject,
};

pub(crate) struct Tree {
    job: OwnedHandle,
    attached: bool,
}

impl Tree {
    #[allow(
        unsafe_code,
        reason = "The unnamed job has a unique non-inheritable owned handle and deliberately permits games to outlive the launcher."
    )]
    pub(in crate::process) fn new() -> io::Result<Self> {
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            job: unsafe { OwnedHandle::from_raw_handle(job) },
            attached: false,
        })
    }

    #[allow(
        unsafe_code,
        reason = "Both handles remain live while the child is assigned to the private game job."
    )]
    pub(in crate::process) fn attach(&mut self, child: &Child) -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(self.job.as_raw_handle(), child.as_raw_handle()) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        self.attached = true;
        Ok(())
    }

    pub(in crate::process) fn poll_exit(
        &self,
        child: &mut Child,
        stopped: bool,
    ) -> io::Result<Option<std::process::ExitStatus>> {
        let status = child.try_wait()?;
        if status.is_some() && stopped && self.attached {
            self.terminate(child)?;
        }
        Ok(status)
    }
    pub(in crate::process) fn process_ids(&self, child: &Child) -> io::Result<Vec<u32>> {
        process_ids(self, child)
    }

    #[allow(
        unsafe_code,
        reason = "Termination addresses only the private job, with a single-child fallback after assignment failure."
    )]
    pub(in crate::process) fn terminate(&self, child: &mut Child) -> io::Result<()> {
        if !self.attached {
            return child.kill();
        }
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(in crate::process) fn interrupt(&self) -> io::Result<()> {
        Ok(())
    }
}

#[allow(
    unsafe_code,
    reason = "The aligned bounded buffer holds the job PID header and its usize process IDs."
)]
fn process_ids(tree: &Tree, child: &Child) -> io::Result<Vec<u32>> {
    if !tree.attached {
        return Ok(vec![child.id()]);
    }
    let mut capacity = 64;
    loop {
        let mut buffer = vec![0usize; capacity + 1];
        let success = unsafe {
            QueryInformationJobObject(
                tree.job.as_raw_handle(),
                JobObjectBasicProcessIdList,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * size_of::<usize>()) as u32,
                std::ptr::null_mut(),
            )
        };
        if success != 0 {
            let count = (buffer[0] >> 32) as usize;
            return Ok(buffer
                .iter()
                .skip(1)
                .take(count.min(capacity))
                .map(|pid| *pid as u32)
                .collect());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(234) || capacity >= 4096 {
            return Err(error);
        }
        capacity *= 2;
    }
}
