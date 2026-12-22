//! Platform-independent virtualization capability policy for RustDroid.
//!
//! This crate turns a host probe from `rustdroid-platform` into a
//! [`CompatibilityReport`], applies guest architecture rules, and owns the
//! remediation text. Only [`CapabilityState::Available`] permits a future VM
//! start to proceed. Software CPU emulation is never offered as a fallback.

#![forbid(unsafe_code)]

use std::fmt;

use rustdroid_core::{CoreError, CpuArchitecture, HostPlatform, VirtualizationBackend};
use rustdroid_platform::{ProbeOutcome, ProbeState};
use serde::Serialize;
use thiserror::Error;

/// The capability state of the required virtualization backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    /// The required API is present and the probe succeeded.
    Available,
    /// The backend or required device is not present.
    Unavailable,
    /// Firmware reports that hardware virtualization is disabled.
    DisabledInFirmware,
    /// The operating-system feature or API is missing.
    FeatureNotInstalled,
    /// The process lacks access to the required device or API.
    PermissionDenied,
    /// The host OS, CPU architecture, or backend combination is not supported.
    Unsupported,
    /// The probe could not determine the state. Detail and evidence are present.
    Unknown,
}

impl CapabilityState {
    /// Reports whether this state permits a future VM start to proceed.
    ///
    /// Only [`CapabilityState::Available`] returns `true`.
    #[must_use]
    pub const fn allows_vm_start(self) -> bool {
        matches!(self, Self::Available)
    }

    /// Returns the lowercase name used in text and JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Unavailable => "unavailable",
            Self::DisabledInFirmware => "disabled_in_firmware",
            Self::FeatureNotInstalled => "feature_not_installed",
            Self::PermissionDenied => "permission_denied",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
        }
    }
}

impl From<ProbeState> for CapabilityState {
    fn from(state: ProbeState) -> Self {
        match state {
            ProbeState::Available => Self::Available,
            ProbeState::Unavailable => Self::Unavailable,
            ProbeState::DisabledInFirmware => Self::DisabledInFirmware,
            ProbeState::FeatureNotInstalled => Self::FeatureNotInstalled,
            ProbeState::PermissionDenied => Self::PermissionDenied,
            ProbeState::Unsupported => Self::Unsupported,
            ProbeState::Unknown => Self::Unknown,
        }
    }
}

impl fmt::Display for CapabilityState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One observed step in the capability report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CapabilityCheck {
    /// A stable identifier for the check.
    pub id: &'static str,
    /// The state observed by this check.
    pub status: CapabilityState,
    /// A short description of what this check observed.
    pub detail: String,
}

/// The backend capability result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VirtualizationCapability {
    /// The overall capability state.
    pub status: CapabilityState,
    /// A short description of the overall result.
    pub detail: String,
    /// What the probe actually observed.
    pub evidence: Vec<String>,
    /// A short, actionable remediation when the state is not available.
    pub remediation: Option<String>,
}

/// The compatibility report produced for a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompatibilityReport {
    /// The host operating system and CPU architecture.
    pub host: HostPlatform,
    /// The hardware virtualization backend required on this host.
    pub backend: VirtualizationBackend,
    /// The capability result for the required backend.
    pub capability: VirtualizationCapability,
    /// Guest architectures allowed by policy on this host.
    pub supported_guest_arches: Vec<CpuArchitecture>,
    /// The individual checks that make up the probe.
    pub checks: Vec<CapabilityCheck>,
}

impl CompatibilityReport {
    /// Probes the current host and builds its compatibility report.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError`] when the build target is not a supported host.
    pub fn assess_host() -> Result<Self, CoreError> {
        let host = HostPlatform::current()?;
        let outcome = rustdroid_platform::probe_host();
        Ok(Self::from_probe(host, outcome))
    }

    /// Builds a report from a host and a probe outcome.
    #[must_use]
    pub fn from_probe(host: HostPlatform, outcome: ProbeOutcome) -> Self {
        let status = CapabilityState::from(outcome.state);
        let backend = VirtualizationBackend::for_host(host.os);
        let checks = outcome
            .checks
            .into_iter()
            .map(|check| CapabilityCheck {
                id: check.id,
                status: CapabilityState::from(check.state),
                detail: check.detail,
            })
            .collect();
        Self {
            host,
            backend,
            capability: VirtualizationCapability {
                status,
                detail: outcome.detail,
                evidence: outcome.evidence,
                remediation: remediation_for(backend, status),
            },
            supported_guest_arches: vec![host.arch],
            checks,
        }
    }

    /// Reports whether the required backend is available.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.capability.status.allows_vm_start()
    }

    /// Renders the report as human-readable text.
    #[must_use]
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        out.push_str("RustDroid doctor\n");
        out.push_str(&format!("Host: {} {}\n", self.host.os, self.host.arch));
        out.push_str(&format!("Backend: {}\n", self.backend));
        out.push_str(&format!("Status: {}\n", self.capability.status));
        out.push_str(&format!("Detail: {}\n", self.capability.detail));
        let arches = self
            .supported_guest_arches
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("Supported guest architectures: {arches}\n"));
        out.push_str("Checks:\n");
        for check in &self.checks {
            out.push_str(&format!(
                "- [{}] {}: {}\n",
                check.status, check.id, check.detail
            ));
        }
        if !self.capability.evidence.is_empty() {
            out.push_str("Evidence:\n");
            for line in &self.capability.evidence {
                out.push_str(&format!("- {line}\n"));
            }
        }
        if let Some(remediation) = &self.capability.remediation {
            out.push_str(&format!("Remediation: {remediation}\n"));
        }
        out.trim_end().to_owned()
    }
}

/// Returns the remediation text for a backend and capability state.
///
/// Returns `None` only for [`CapabilityState::Available`]. Remediation text is
/// advice for the user; RustDroid never runs these steps itself.
#[must_use]
pub fn remediation_for(backend: VirtualizationBackend, status: CapabilityState) -> Option<String> {
    let message = match status {
        CapabilityState::Available => return None,
        CapabilityState::Unsupported => {
            "Use a supported host OS and CPU architecture. RustDroid does not use software CPU emulation."
        }
        CapabilityState::Unknown => {
            "Review the probe evidence and error codes, then run `rustdroid doctor` again."
        }
        CapabilityState::DisabledInFirmware => match backend {
            VirtualizationBackend::Whpx => {
                "Enable hardware virtualization (VT-x or AMD-V) in firmware settings and restart Windows."
            }
            VirtualizationBackend::Kvm | VirtualizationBackend::HypervisorFramework => {
                "Enable hardware virtualization (VT-x or AMD-V) in firmware settings and restart the host."
            }
        },
        CapabilityState::FeatureNotInstalled => match backend {
            VirtualizationBackend::Whpx => {
                "Enable the Windows Hypervisor Platform optional feature in Windows and restart."
            }
            VirtualizationBackend::Kvm => {
                "Load the KVM kernel module and make sure /dev/kvm is available."
            }
            VirtualizationBackend::HypervisorFramework => {
                "Use a macOS version and hardware that provide Hypervisor.framework."
            }
        },
        CapabilityState::PermissionDenied => match backend {
            VirtualizationBackend::Whpx => {
                "Check that this process is allowed to use the Windows Hypervisor Platform API."
            }
            VirtualizationBackend::Kvm => {
                "Grant the user read and write access to /dev/kvm (for example, add the user to the kvm group) and sign in again."
            }
            VirtualizationBackend::HypervisorFramework => {
                "Sign the binary with the com.apple.security.hypervisor entitlement and verify its code signature."
            }
        },
        CapabilityState::Unavailable => match backend {
            VirtualizationBackend::Whpx => {
                "Enable the Windows Hypervisor Platform feature and make sure the Windows hypervisor is running."
            }
            VirtualizationBackend::Kvm => {
                "Make sure the KVM kernel module is loaded and that /dev/kvm is visible to this process. Containers often hide it."
            }
            VirtualizationBackend::HypervisorFramework => {
                "Hypervisor.framework is not supported on this host or is unavailable in this environment."
            }
        },
    };
    Some(message.to_owned())
}

/// Reports whether a guest architecture is allowed on a host architecture.
///
/// Only matching host and guest architectures are allowed. Cross-architecture
/// guests would need software CPU emulation, which RustDroid does not use.
#[must_use]
pub const fn guest_architecture_allowed(host: CpuArchitecture, guest: CpuArchitecture) -> bool {
    matches!(
        (host, guest),
        (CpuArchitecture::X86_64, CpuArchitecture::X86_64)
            | (CpuArchitecture::Aarch64, CpuArchitecture::Aarch64)
    )
}

/// An error caused by an incompatible guest architecture.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HypervisorError {
    /// The guest architecture cannot run natively on the host architecture.
    #[error(
        "guest architecture {guest} is not supported on host architecture {host}: \
         RustDroid does not use software CPU emulation"
    )]
    UnsupportedGuestArchitecture {
        /// The host CPU architecture.
        host: CpuArchitecture,
        /// The requested guest CPU architecture.
        guest: CpuArchitecture,
    },
}

/// Checks that a guest architecture can run natively on a host architecture.
///
/// # Errors
///
/// Returns [`HypervisorError::UnsupportedGuestArchitecture`] when the
/// architectures differ.
pub fn require_guest_architecture(
    host: CpuArchitecture,
    guest: CpuArchitecture,
) -> Result<(), HypervisorError> {
    if guest_architecture_allowed(host, guest) {
        Ok(())
    } else {
        Err(HypervisorError::UnsupportedGuestArchitecture { host, guest })
    }
}
