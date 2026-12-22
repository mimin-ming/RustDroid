//! Typed errors for shared RustDroid values.

use thiserror::Error;

use crate::types::VmState;

/// An error caused by an invalid shared value or lifecycle transition.
///
/// These errors describe user-correctable input or an invalid state change.
/// They do not wrap operating-system or backend failures. Those errors belong
/// to the subsystem that performs the operation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// The host operating system is not one of the supported targets.
    #[error("unsupported host operating system: {os}")]
    UnsupportedHostOs {
        /// The operating-system name reported by the Rust target.
        os: &'static str,
    },

    /// The host CPU architecture is not one of the supported targets.
    #[error("unsupported host CPU architecture: {arch}")]
    UnsupportedHostArch {
        /// The architecture name reported by the Rust target.
        arch: &'static str,
    },

    /// The Android version is outside the supported range of 10 through 16.
    #[error("invalid Android version {major}: supported versions are 10 through 16")]
    InvalidAndroidVersion {
        /// The rejected major Android version.
        major: u8,
    },

    /// A log level name is not valid.
    #[error("invalid log level {value:?}: expected trace, debug, info, warn, or error")]
    InvalidLogLevel {
        /// The rejected log level text.
        value: String,
    },

    /// A VM identifier is empty, too long, unsafe for file names, or reserved.
    #[error("invalid VM identifier {value:?}: {reason}")]
    InvalidVmId {
        /// The rejected identifier.
        value: String,
        /// A short explanation of the failed rule.
        reason: &'static str,
    },

    /// A VM state change is not allowed by the lifecycle rules.
    #[error("invalid VM state transition from {from} to {to}")]
    InvalidStateTransition {
        /// The current state.
        from: VmState,
        /// The requested next state.
        to: VmState,
    },
}
