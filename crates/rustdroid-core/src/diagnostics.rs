//! Host and build diagnostics for support reports.

use std::num::NonZeroUsize;

use serde::Serialize;

use crate::{
    error::CoreError,
    types::{CpuArchitecture, HostOs, HostPlatform, VirtualizationBackend},
};

/// The product name shown in diagnostics.
pub const PRODUCT_NAME: &str = "RustDroid";

/// A snapshot of host and build information.
///
/// The snapshot includes the virtualization backend that the host requires.
/// It does not prove that the backend is installed, enabled, or permitted.
/// The `rustdroid doctor` command in `rustdroid-cli` checks capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiagnosticSnapshot {
    /// The product name.
    pub product: &'static str,
    /// The version of `rustdroid-core`.
    pub version: &'static str,
    /// The supported host operating system.
    pub host_os: HostOs,
    /// The supported host CPU architecture.
    pub host_arch: CpuArchitecture,
    /// The hardware virtualization backend required on this host.
    pub expected_virtualization_backend: VirtualizationBackend,
    /// The number of logical CPUs available to the process, or 1 if unknown.
    pub logical_cpu_count: usize,
    /// `"debug"` for debug builds and `"release"` for optimized builds.
    pub build_profile: &'static str,
}

impl DiagnosticSnapshot {
    /// Collects host and build information for the current process.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] when the build target is not supported.
    pub fn collect() -> Result<Self, CoreError> {
        let host = HostPlatform::current()?;
        let expected_virtualization_backend = VirtualizationBackend::for_host(host.os);
        let logical_cpu_count = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let build_profile = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };

        Ok(Self {
            product: PRODUCT_NAME,
            version: env!("CARGO_PKG_VERSION"),
            host_os: host.os,
            host_arch: host.arch,
            expected_virtualization_backend,
            logical_cpu_count,
            build_profile,
        })
    }

    /// Renders the snapshot as human-readable text.
    #[must_use]
    pub fn render_text(&self) -> String {
        format!(
            "{product} {version}\n\
             Host: {host_os} {host_arch}\n\
             Expected virtualization backend: {backend}\n\
             Virtualization availability: not probed (run `rustdroid doctor`)\n\
             Logical CPUs: {logical_cpu_count}\n\
             Build profile: {build_profile}",
            product = self.product,
            version = self.version,
            host_os = self.host_os,
            host_arch = self.host_arch,
            backend = self.expected_virtualization_backend,
            logical_cpu_count = self.logical_cpu_count,
            build_profile = self.build_profile,
        )
    }
}
