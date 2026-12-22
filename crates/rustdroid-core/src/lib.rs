//! Shared foundation for RustDroid.
//!
//! This crate contains platform-independent values and services that every
//! other RustDroid crate can use without depending on a hypervisor, QEMU,
//! Android, or a graphical interface. Operating-system probes and process
//! control belong in other crates.
//!
//! M1 provides:
//!
//! - shared host, Android version, VM identifier and VM state types;
//! - typed errors for validation, configuration and logging;
//! - validated TOML configuration;
//! - structured logging with console or file output;
//! - a diagnostic snapshot of the host and build.
//!
//! The diagnostic snapshot does not check whether hardware virtualization is
//! available. The `rustdroid-platform` and `rustdroid-hypervisor` crates
//! provide that check.

#![forbid(unsafe_code)]

pub mod config;
pub mod diagnostics;
pub mod error;
pub mod logging;
pub mod types;

pub use config::{ConfigError, CoreConfig, MAX_CONFIG_BYTES};
pub use diagnostics::{DiagnosticSnapshot, PRODUCT_NAME};
pub use error::CoreError;
pub use logging::{
    LogDestination, LogFormat, LogLevel, LoggingError, LoggingGuard, LoggingSettings, init_logging,
};
pub use types::{
    AndroidVersion, CpuArchitecture, HostOs, HostPlatform, VirtualizationBackend, VmId, VmState,
};
