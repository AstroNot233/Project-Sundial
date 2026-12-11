// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A private job that kills every assigned process when it closes.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

pub(super) struct Tree {
    job: OwnedHandle,
}

/// Holds the primary thread until the process belongs to its private job.
pub(super) fn isolate(command: &mut Command) {
    command
        .creation_flags(CREATE_SUSPENDED | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
}

impl Tree {
    #[allow(
        unsafe_code,
        reason = "A fresh unnamed job with null attributes is private and non-inheritable."
    )]
    pub(super) fn new() -> io::Result<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let (job, set) = unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let set = SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            );
            (job, set)
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { job })
    }

    #[allow(
        unsafe_code,
        reason = "The live child is suspended until assignment, and its thread handle's process is verified."
    )]
    pub(super) fn attach(&mut self, child: &Child) -> io::Result<()> {
        let process = child.id();
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        unsafe {
            if AssignProcessToJobObject(self.job.as_raw_handle(), child.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let snapshot = OwnedHandle::from_raw_handle(snapshot);
            let mut available = Thread32First(snapshot.as_raw_handle(), &mut entry);
            while available != 0 && entry.th32OwnerProcessID != process {
                entry.dwSize = size_of::<THREADENTRY32>() as u32;
                available = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            if available == 0 {
                return Err(io::Error::last_os_error());
            }
            let thread = OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                0,
                entry.th32ThreadID,
            );
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            let thread = OwnedHandle::from_raw_handle(thread);
            if GetProcessIdOfThread(thread.as_raw_handle()) != process {
                return Err(io::Error::other("the suspended processor thread changed"));
            }
            if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    #[allow(
        unsafe_code,
        reason = "Terminates only the private job this tree owns."
    )]
    pub(super) fn terminate(&self) -> io::Result<()> {
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[allow(
        unsafe_code,
        reason = "The accounting query writes into a correctly sized live buffer."
    )]
    pub(super) fn is_empty(&self) -> io::Result<bool> {
        let mut stats = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let queried = unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                std::ptr::from_mut(&mut stats).cast(),
                size_of_val(&stats) as u32,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(stats.ActiveProcesses == 0)
    }
}
