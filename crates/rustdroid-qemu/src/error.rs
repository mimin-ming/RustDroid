//! Error types for QEMU discovery and control.

use std::{path::PathBuf, time::Duration};

use rustdroid_core::CpuArchitecture;
use rustdroid_vm::BackendError;
use thiserror::Error;

use crate::qmp::QmpError;
use crate::version::QemuVersion;

/// An error from QEMU discovery, launch, QMP control, or process supervision.
#[derive(Debug, Error)]
pub enum QemuError {
    /// No QEMU binary was found for the guest architecture.
    #[error("QEMU binary for {arch} was not found; checked: {checked}")]
    NotFound {
        /// The guest architecture.
        arch: CpuArchitecture,
        /// The locations that were checked.
        checked: String,
    },

    /// The explicit QEMU path is not a file.
    #[error("QEMU path is not a file: {}", .path.display())]
    NotAFile {
        /// The rejected path.
        path: PathBuf,
    },

    /// The QEMU path is not executable for the current user.
    #[error("QEMU path is not executable: {}", .path.display())]
    NotExecutable {
        /// The rejected path.
        path: PathBuf,
    },

    /// The version probe process could not start.
    #[error("failed to run {} --version: {source}", .path.display())]
    VersionSpawn {
        /// The QEMU path.
        path: PathBuf,
        /// The operating-system error.
        #[source]
        source: std::io::Error,
    },

    /// The version probe timed out.
    #[error("{} --version timed out after {timeout:?}", .path.display())]
    VersionTimeout {
        /// The QEMU path.
        path: PathBuf,
        /// The timeout that expired.
        timeout: Duration,
    },

    /// The version probe exited with a failure status.
    #[error("{} --version failed with {status}", .path.display())]
    VersionFailed {
        /// The QEMU path.
        path: PathBuf,
        /// The exit status description.
        status: String,
    },

    /// The version line did not have the expected format.
    #[error("unparsable QEMU version line: {line:?}")]
    UnparsableVersion {
        /// The raw first line of output.
        line: String,
    },

    /// The QEMU version is below the minimum.
    #[error("unsupported QEMU version {found}; minimum supported version is {minimum}")]
    UnsupportedVersion {
        /// The detected version.
        found: QemuVersion,
        /// The minimum supported version.
        minimum: QemuVersion,
    },

    /// The runtime directory could not be created.
    #[error("failed to create runtime directory: {detail}")]
    RuntimeDir {
        /// The operating-system error text.
        detail: String,
    },

    /// The QMP endpoint could not be allocated.
    #[error("failed to allocate QMP endpoint: {detail}")]
    QmpEndpoint {
        /// The operating-system error text.
        detail: String,
    },

    /// QEMU could not be started.
    #[error("failed to start QEMU: {source}")]
    Spawn {
        /// The operating-system error.
        #[source]
        source: std::io::Error,
    },

    /// The QMP connection could not be established.
    #[error("QMP connection failed: {detail}")]
    QmpConnect {
        /// What was observed.
        detail: String,
    },

    /// A QMP protocol or transport error occurred.
    #[error("QMP failure: {0}")]
    Qmp(#[from] QmpError),

    /// QEMU did not prove that the requested native accelerator is active.
    #[error("QEMU did not prove native acceleration: {detail}")]
    AccelerationNotProven {
        /// What QEMU reported.
        detail: String,
    },

    /// QEMU reported an unexpected VM status.
    #[error("unexpected QEMU status: {status}")]
    UnexpectedStatus {
        /// The reported status.
        status: String,
    },

    /// The QEMU process exited when it should have been running.
    #[error("QEMU exited unexpectedly: {detail}")]
    UnexpectedExit {
        /// Exit details and bounded diagnostics.
        detail: String,
    },

    /// A stop request did not complete cleanly.
    #[error("QEMU stop failed: {detail}")]
    StopFailed {
        /// What happened during the stop.
        detail: String,
    },

    /// No QEMU process is running.
    #[error("QEMU is not running")]
    NotRunning,

    /// The launch configuration or request is invalid.
    #[error("invalid QEMU launch configuration: {message}")]
    InvalidConfig {
        /// What is invalid.
        message: String,
    },
}

impl QemuError {
    /// Returns a short user-facing message for this error.
    #[must_use]
    pub fn user_message(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "QEMU binary was not found for this guest architecture",
            Self::NotAFile { .. } | Self::NotExecutable { .. } => {
                "The configured QEMU path is not a usable executable"
            }
            Self::VersionSpawn { .. }
            | Self::VersionTimeout { .. }
            | Self::VersionFailed { .. } => "Could not verify the QEMU binary",
            Self::UnparsableVersion { .. } | Self::UnsupportedVersion { .. } => {
                "The QEMU version is not supported"
            }
            Self::RuntimeDir { .. } | Self::QmpEndpoint { .. } => {
                "Could not create the private runtime directory or QMP endpoint"
            }
            Self::Spawn { .. } => "Could not start QEMU",
            Self::QmpConnect { .. } | Self::Qmp(_) => "QEMU QMP control failed",
            Self::AccelerationNotProven { .. } => "QEMU did not prove native hardware acceleration",
            Self::UnexpectedStatus { .. } | Self::UnexpectedExit { .. } => {
                "The QEMU process failed"
            }
            Self::StopFailed { .. } => "QEMU did not stop cleanly",
            Self::NotRunning => "QEMU is not running",
            Self::InvalidConfig { .. } => "The QEMU launch configuration is invalid",
        }
    }

    /// Converts this error into a backend error with short message and detail.
    #[must_use]
    pub fn into_backend_error(self) -> BackendError {
        let message = self.user_message().to_owned();
        let detail = self.to_string();
        BackendError::new(message, detail)
    }
}
