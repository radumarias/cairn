//! Windows: a child process and everything it starts, held in one job object.
//!
//! The child is started suspended (and in a new console process group), put in a new job that kills its members
//! when its last handle closes, then resumed. It is in the job before it runs,
//! so every process it starts is in the job too. Terminating the job (or
//! dropping the [`Job`]) kills the whole tree: the Windows counterpart of
//! killing the process group on Unix.
//!
//! The same module lives in `cairn-graph` (`src/engine/job.rs`); the two crates share
//! no dependency but the contract crate.

// The Win32 calls below are foreign functions; each block says why it is sound.
#![allow(unsafe_code)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

/// The creation flags to start the child with: suspended, so it joins the
/// job before it runs, and in a new process group, so a Ctrl-C in Cairn's
/// console does not reach it (as on Unix, Cairn ends it).
pub(crate) const CREATION_FLAGS: u32 = CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP;

/// A job object that kills every process in it when it is dropped.
#[derive(Debug)]
pub(crate) struct Job(OwnedHandle);

impl Job {
    /// Puts the suspended process `process` (id `pid`) in a new job, then
    /// resumes it. On error the process is still suspended; the caller kills it.
    pub(crate) fn contain(process: RawHandle, pid: u32) -> io::Result<Job> {
        let job = Job::new()?;
        // SAFETY: both handles are open: the job was just created and is owned
        // by `job`; `process` belongs to a child the caller has not waited for.
        if unsafe { AssignProcessToJobObject(job.handle(), process as HANDLE) } == 0 {
            return Err(io::Error::last_os_error());
        }
        resume_threads(pid)?;
        Ok(job)
    }

    fn new() -> io::Result<Job> {
        // SAFETY: null attributes and a null name are allowed; they ask for an
        // unnamed job with a default security descriptor.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a new, valid handle that nothing else owns.
        let job = Job(unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) });
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is the struct this information class names, and the
        // length passed is its size; the job handle is open.
        let ok = unsafe {
            SetInformationJobObject(
                job.handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Kills every process in the job. Errors are ignored: the job may
    /// already be empty.
    pub(crate) fn terminate(&self) {
        // SAFETY: the job handle is open for as long as `self` lives.
        unsafe { TerminateJobObject(self.handle(), 1) };
    }

    fn handle(&self) -> HANDLE {
        self.0.as_raw_handle() as HANDLE
    }
}

/// Resumes every thread of process `pid`. A process started suspended has one.
fn resume_threads(pid: u32) -> io::Result<()> {
    // SAFETY: a thread snapshot takes no pointer; the returned handle is checked.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a new, valid handle that nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..THREADENTRY32::default()
    };
    let mut resumed = 0;
    // SAFETY: the snapshot handle is open and `entry` is a THREADENTRY32 with
    // `dwSize` set, as both calls require.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle() as HANDLE, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: OpenThread takes no pointer; the handle is checked and
            // owned at once.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `thread` is a new, valid handle that nothing else owns.
            let thread = unsafe { OwnedHandle::from_raw_handle(thread as RawHandle) };
            // SAFETY: the thread handle is open with THREAD_SUSPEND_RESUME access.
            if unsafe { ResumeThread(thread.as_raw_handle() as HANDLE) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            resumed += 1;
        }
        // SAFETY: as for Thread32First.
        more = unsafe { Thread32Next(snapshot.as_raw_handle() as HANDLE, &mut entry) } != 0;
    }
    if resumed == 0 {
        return Err(io::Error::other(format!(
            "no thread of process {pid} to resume"
        )));
    }
    Ok(())
}
