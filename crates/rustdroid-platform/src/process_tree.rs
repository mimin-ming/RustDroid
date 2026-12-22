//! Process-tree ownership and cleanup.
//!
//! A [`ProcessTree`] owns a group of related processes so that forced
//! termination also ends child processes started by QEMU.
//!
//! - **Windows**: the process is assigned to a Job Object with the
//!   kill-on-close limit. Closing the handle, on drop or termination, ends
//!   every process in the job.
//! - **Linux and macOS**: the caller must start the process as the leader of
//!   its own process group (`process_group(0)` on Unix). The tree kills that
//!   process group with `SIGKILL` on termination or drop.
//!
//! Other hosts return [`ProcessTreeError`] from [`ProcessTree::attach`].

use std::fmt;

/// An error from a process-tree operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessTreeError {
    operation: &'static str,
    detail: String,
}

impl ProcessTreeError {
    pub(crate) fn new(operation: &'static str, detail: impl Into<String>) -> Self {
        Self {
            operation,
            detail: detail.into(),
        }
    }

    /// Returns the operation that failed, such as `attach` or `terminate`.
    #[must_use]
    pub fn operation(&self) -> &'static str {
        self.operation
    }

    /// Returns the developer detail for the failure.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for ProcessTreeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "process-tree {} failed: {}",
            self.operation, self.detail
        )
    }
}

impl std::error::Error for ProcessTreeError {}

/// An owned process tree for one child process and its descendants.
pub struct ProcessTree {
    tree: imp::Tree,
}

impl ProcessTree {
    /// Attaches a newly started child process to a new tree.
    ///
    /// `pid` is the process identifier of the direct child. On Linux and macOS
    /// the child must already be a process-group leader.
    ///
    /// # Errors
    ///
    /// Returns a [`ProcessTreeError`] when the operating system rejects the
    /// operation or the host is unsupported.
    pub fn attach(pid: u32) -> Result<Self, ProcessTreeError> {
        imp::attach(pid).map(|tree| Self { tree })
    }

    /// Terminates every process in the tree.
    ///
    /// # Errors
    ///
    /// Returns a [`ProcessTreeError`] when the operating system rejects the
    /// termination request.
    pub fn terminate_all(&self) -> Result<(), ProcessTreeError> {
        imp::terminate_all(&self.tree)
    }

    /// Stops automatic cleanup on drop.
    ///
    /// Use this after the direct child has exited normally. The tree no longer
    /// kills anything on drop.
    pub fn disarm(&mut self) {
        imp::disarm(&mut self.tree);
    }
}

#[cfg(target_os = "windows")]
#[path = "process_tree_windows.rs"]
mod imp;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "process_tree_unix.rs"]
mod imp;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod imp {
    use super::ProcessTreeError;

    pub(crate) struct Tree;

    pub(crate) fn attach(_pid: u32) -> Result<Tree, ProcessTreeError> {
        Err(ProcessTreeError::new(
            "attach",
            "process-tree cleanup is not supported on this host",
        ))
    }

    pub(crate) fn terminate_all(_tree: &Tree) -> Result<(), ProcessTreeError> {
        Err(ProcessTreeError::new(
            "terminate",
            "process-tree cleanup is not supported on this host",
        ))
    }

    pub(crate) fn disarm(_tree: &mut Tree) {}
}
