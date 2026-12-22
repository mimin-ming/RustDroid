//! Library target for the RustDroid CLI.

pub mod boot_config;

pub use boot_config::{BootConfigOptions, build_qemu_backend_config};
