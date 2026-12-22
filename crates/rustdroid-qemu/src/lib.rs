//! QEMU discovery, QMP control, and process supervision for RustDroid.
//!
//! This crate implements `rustdroid_vm::VmBackend` with an external QEMU
//! process. It always passes a native hardware accelerator (`whpx`, `kvm`, or
//! `hvf`), verifies the active accelerator through QMP, and never retries with
//! software CPU emulation.

#![forbid(unsafe_code)]

pub mod args;
pub mod backend;
pub mod discovery;
pub mod error;
pub mod qmp;
pub mod transport;
pub mod version;

pub use args::{
    DisplayMode, DriveFormat, DriveSpec, QemuLaunchSpec, build_qemu_args, qemu_binary_name,
};
pub use backend::{QemuBackend, QemuBackendConfig};
pub use discovery::{QemuInstallation, QemuTimeouts, discover_qemu, discover_qemu_in};
pub use error::QemuError;
pub use qmp::{MAX_QMP_EVENTS, MAX_QMP_MESSAGE_BYTES, QmpClient, QmpError, QmpEvent};
pub use transport::{QmpEndpoint, QmpStream};
pub use version::{MINIMUM_QEMU_VERSION, QemuVersion, parse_version_line};
