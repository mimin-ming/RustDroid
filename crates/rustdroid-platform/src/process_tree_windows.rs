//! Windows Job Object process-tree ownership.
//!
//! The job is anonymous and has `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. When the
//! last handle to the job closes, Windows terminates every process in the job.
//! [`Tree::disarm`] has no effect because the handle closes only when the tree
//! is dropped.

#[allow(unsafe_code)]
mod ffi {
    use std::{
        ffi::c_void,
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
    };

    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    use crate::ProcessTreeError;

    #[derive(Debug)]
    pub(crate) struct Tree {
        job: OwnedHandle,
    }

    fn last_error() -> u32 {
        // SAFETY: GetLastError has no preconditions. It is called immediately
        // after a failed Win32 call on the same thread.
        unsafe { GetLastError() }
    }

    pub(crate) fn attach(pid: u32) -> Result<Tree, ProcessTreeError> {
        if pid == 0 {
            return Err(ProcessTreeError::new(
                "attach",
                "process identifier 0 is not a valid child process",
            ));
        }

        // SAFETY: OpenProcess takes a constant access mask, no inherited
        // handle, and the target process identifier. The returned handle is
        // owned and converted below.
        let process_raw = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process_raw.is_null() {
            return Err(ProcessTreeError::new(
                "attach",
                format!(
                    "OpenProcess failed for pid {pid} (Win32 error {})",
                    last_error()
                ),
            ));
        }
        // SAFETY: process_raw is an owned process handle returned by
        // OpenProcess.
        let process = unsafe { OwnedHandle::from_raw_handle(process_raw as _) };

        // SAFETY: A null security attributes pointer and a null name create an
        // anonymous job object. The returned handle is owned and converted below.
        let job_raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if job_raw.is_null() {
            let code = last_error();
            return Err(ProcessTreeError::new(
                "attach",
                format!("CreateJobObjectW failed (Win32 error {code})"),
            ));
        }
        // SAFETY: job_raw is an owned job handle returned by CreateJobObjectW.
        let job = unsafe { OwnedHandle::from_raw_handle(job_raw as _) };

        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` is an initialized JOBOBJECT_EXTENDED_LIMIT_INFORMATION
        // and the length matches its size. The job handle is valid.
        let set = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                ptr::from_ref(&info).cast::<c_void>(),
                u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                    .unwrap_or(u32::MAX),
            )
        };
        if set == 0 {
            let code = last_error();
            return Err(ProcessTreeError::new(
                "attach",
                format!("SetInformationJobObject failed (Win32 error {code})"),
            ));
        }

        // SAFETY: job and process are valid handles. Assigning a process that
        // is already in another job requires nested jobs (Windows 8 or later);
        // a refusal is reported as an error below.
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) };
        if assigned == 0 {
            let code = last_error();
            return Err(ProcessTreeError::new(
                "attach",
                format!("AssignProcessToJobObject failed for pid {pid} (Win32 error {code})"),
            ));
        }

        Ok(Tree { job })
    }

    pub(crate) fn terminate_all(tree: &Tree) -> Result<(), ProcessTreeError> {
        // SAFETY: tree.job is a valid open Job Object handle. TerminateJobObject
        // ends every process in the job.
        let result = unsafe { TerminateJobObject(tree.job.as_raw_handle(), 1) };
        if result == 0 {
            return Err(ProcessTreeError::new(
                "terminate",
                format!("TerminateJobObject failed (Win32 error {})", last_error()),
            ));
        }
        Ok(())
    }

    pub(crate) fn disarm(_tree: &mut Tree) {}
}

pub(crate) use ffi::{Tree, attach, disarm, terminate_all};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_rejects_zero_pid() {
        let error = attach(0).expect_err("pid 0 is invalid");
        assert_eq!(error.operation(), "attach");
    }
}
