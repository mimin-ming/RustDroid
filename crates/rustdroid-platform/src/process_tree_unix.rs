//! Unix process-group cleanup.
//!
//! The direct child must be a process-group leader, created with
//! `process_group(0)`. Its process-group identifier then equals its process
//! identifier. Killing the group with `SIGKILL` ends the child and its
//! descendants that stayed in the group.

#[allow(unsafe_code)]
mod ffi {
    use super::ProcessTreeError;

    #[derive(Debug)]
    pub(crate) struct Tree {
        pgid: libc::pid_t,
        armed: bool,
    }

    pub(crate) fn attach(pid: u32) -> Result<Tree, ProcessTreeError> {
        let pgid = libc::pid_t::try_from(pid).map_err(|_| {
            ProcessTreeError::new(
                "attach",
                format!("process identifier {pid} does not fit in a process-group identifier"),
            )
        })?;
        if pgid <= 0 {
            return Err(ProcessTreeError::new(
                "attach",
                "process identifier 0 is not a valid child process",
            ));
        }
        Ok(Tree { pgid, armed: true })
    }

    fn kill_group(pgid: libc::pid_t) -> Result<(), ProcessTreeError> {
        // SAFETY: kill is called with a negative process-group identifier and
        // SIGKILL. The identifier came from a child that the caller started as
        // a group leader, and no pointer arguments are used.
        let result = unsafe { libc::kill(-pgid, libc::SIGKILL) };
        if result == 0 {
            return Ok(());
        }
        let code = std::io::Error::last_os_error();
        if code.raw_os_error() == Some(libc::ESRCH) {
            // No process in the group exists. The tree is already gone.
            return Ok(());
        }
        Err(ProcessTreeError::new(
            "terminate",
            format!("kill(-{pgid}, SIGKILL) failed: {code}"),
        ))
    }

    pub(crate) fn terminate_all(tree: &Tree) -> Result<(), ProcessTreeError> {
        kill_group(tree.pgid)
    }

    pub(crate) fn disarm(tree: &mut Tree) {
        tree.armed = false;
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            if self.armed {
                let _ = kill_group(self.pgid);
            }
        }
    }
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
