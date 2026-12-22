//! Host capability probes for RustDroid.
//!
//! This crate is the only crate that uses operating-system APIs directly. It
//! returns plain data about the host: a state, a short detail, observed
//! evidence, and individual probe checks. It does not print messages, decide
//! remediation text, or start QEMU. M3 adds process-tree ownership: a Windows
//! Job Object with kill-on-close and a Unix process-group kill helper.
//!
//! Operating-system code is isolated in one private module per host and is
//! selected at compile time. Each module that uses FFI has a narrow
//! `allow(unsafe_code)` attribute.

mod checks;
pub mod fs;
pub mod process_tree;

pub use checks::{ProbeCheck, ProbeOutcome, ProbeState};
pub use fs::{ExclusiveLock, available_bytes, lock_file_exclusive};
pub use process_tree::{ProcessTree, ProcessTreeError};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod active {
    pub(crate) use super::windows::probe;
}

#[cfg(target_os = "linux")]
mod active {
    pub(crate) use super::linux::probe;
}

#[cfg(target_os = "macos")]
mod active {
    pub(crate) use super::macos::probe;
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod active {
    use super::{ProbeCheck, ProbeOutcome, ProbeState};

    pub(crate) fn probe() -> ProbeOutcome {
        let detail = format!(
            "host OS {} and architecture {} are not supported",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        ProbeOutcome {
            state: ProbeState::Unsupported,
            detail: detail.clone(),
            evidence: vec![detail],
            checks: vec![ProbeCheck {
                id: "host-platform",
                state: ProbeState::Unsupported,
                detail: "host platform is not supported".to_owned(),
            }],
        }
    }
}

/// Runs the read-only virtualization probe for the current host.
///
/// The probe never changes host settings, never allocates guest resources
/// beyond a short-lived Hypervisor.framework probe on macOS, and never reports
/// software CPU emulation as an alternative.
#[must_use]
pub fn probe_host() -> ProbeOutcome {
    active::probe()
}
