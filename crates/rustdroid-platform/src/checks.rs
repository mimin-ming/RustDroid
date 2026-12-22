//! Platform-independent probe result types.

/// The result state of a host capability probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProbeState {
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
    /// The probe could not determine the state. Detail is required.
    Unknown,
}

/// One observed step of a probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeCheck {
    /// A stable identifier for the check, such as `linux-kvm-device`.
    pub id: &'static str,
    /// The state observed by this check.
    pub state: ProbeState,
    /// A short description of what this check observed.
    pub detail: String,
}

/// The result of a host capability probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOutcome {
    /// The overall probe state.
    pub state: ProbeState,
    /// A short description of the overall result.
    pub detail: String,
    /// What the probe actually observed, such as API results and error codes.
    pub evidence: Vec<String>,
    /// The individual checks that make up the probe.
    pub checks: Vec<ProbeCheck>,
}
