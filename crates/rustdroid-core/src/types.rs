//! Shared value types used across RustDroid crates.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::CoreError;

/// A supported host operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostOs {
    /// Microsoft Windows.
    Windows,
    /// Linux.
    Linux,
    /// Apple macOS.
    MacOs,
}

impl HostOs {
    /// Returns the operating system of the current build target.
    ///
    /// Returns `None` when RustDroid is compiled for an unsupported target.
    #[must_use]
    pub const fn current() -> Option<Self> {
        if cfg!(target_os = "windows") {
            Some(Self::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else if cfg!(target_os = "macos") {
            Some(Self::MacOs)
        } else {
            None
        }
    }

    /// Returns the user-facing name of the operating system.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
        }
    }
}

impl fmt::Display for HostOs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.display_name())
    }
}

/// A supported CPU architecture for a host or an Android guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuArchitecture {
    /// 64-bit x86, also called AMD64.
    X86_64,
    /// 64-bit ARM, also called ARM64 or AArch64.
    Aarch64,
}

impl CpuArchitecture {
    /// Returns the CPU architecture of the current build target.
    ///
    /// Returns `None` when RustDroid is compiled for an unsupported target.
    #[must_use]
    pub const fn current() -> Option<Self> {
        if cfg!(target_arch = "x86_64") {
            Some(Self::X86_64)
        } else if cfg!(target_arch = "aarch64") {
            Some(Self::Aarch64)
        } else {
            None
        }
    }

    /// Returns the architecture name used by Rust targets and QEMU binaries.
    #[must_use]
    pub const fn target_name(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }
}

impl fmt::Display for CpuArchitecture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.target_name())
    }
}

/// The hardware virtualization backend required on a host operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VirtualizationBackend {
    /// Windows Hypervisor Platform.
    Whpx,
    /// Linux Kernel-based Virtual Machine.
    Kvm,
    /// Apple Hypervisor.framework.
    HypervisorFramework,
}

impl VirtualizationBackend {
    /// Returns the backend assigned to the given host operating system.
    #[must_use]
    pub const fn for_host(host: HostOs) -> Self {
        match host {
            HostOs::Windows => Self::Whpx,
            HostOs::Linux => Self::Kvm,
            HostOs::MacOs => Self::HypervisorFramework,
        }
    }

    /// Returns the accelerator name that QEMU uses for this backend.
    #[must_use]
    pub const fn qemu_accelerator_name(self) -> &'static str {
        match self {
            Self::Whpx => "whpx",
            Self::Kvm => "kvm",
            Self::HypervisorFramework => "hvf",
        }
    }

    /// Returns the user-facing backend name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Whpx => "Windows Hypervisor Platform (WHPX)",
            Self::Kvm => "Kernel-based Virtual Machine (KVM)",
            Self::HypervisorFramework => "Hypervisor.framework (HVF)",
        }
    }
}

impl fmt::Display for VirtualizationBackend {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.display_name())
    }
}

/// The operating system and CPU architecture of the current build target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HostPlatform {
    /// The host operating system.
    pub os: HostOs,
    /// The host CPU architecture.
    pub arch: CpuArchitecture,
}

impl HostPlatform {
    /// Detects the host platform from the Rust build target.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::UnsupportedHostOs`] or
    /// [`CoreError::UnsupportedHostArch`] when the target is not supported.
    pub fn current() -> Result<Self, CoreError> {
        let os = HostOs::current().ok_or(CoreError::UnsupportedHostOs {
            os: std::env::consts::OS,
        })?;
        let arch = CpuArchitecture::current().ok_or(CoreError::UnsupportedHostArch {
            arch: std::env::consts::ARCH,
        })?;
        Ok(Self { os, arch })
    }
}

impl fmt::Display for HostPlatform {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.os, self.arch)
    }
}

/// A supported Android major version.
///
/// RustDroid supports Android 10 through Android 16. Android 12L is a minor
/// release of Android 12 and is therefore not a separate value here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct AndroidVersion(u8);

impl AndroidVersion {
    /// The lowest supported major Android version.
    pub const MIN_SUPPORTED: u8 = 10;
    /// The highest supported major Android version.
    pub const MAX_SUPPORTED: u8 = 16;

    /// Creates an Android version from a major version number.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidAndroidVersion`] when `major` is outside
    /// the range 10 through 16.
    pub const fn new(major: u8) -> Result<Self, CoreError> {
        if major >= Self::MIN_SUPPORTED && major <= Self::MAX_SUPPORTED {
            Ok(Self(major))
        } else {
            Err(CoreError::InvalidAndroidVersion { major })
        }
    }

    /// Returns the major Android version.
    #[must_use]
    pub const fn major(self) -> u8 {
        self.0
    }

    /// Returns the API level assigned to this major version.
    ///
    /// The mapping uses the first API level of each major release. Android 12L
    /// (API level 32) is treated as part of Android 12.
    #[must_use]
    pub const fn api_level(self) -> u32 {
        match self.0 {
            10 => 29,
            11 => 30,
            12 => 31,
            13 => 33,
            14 => 34,
            15 => 35,
            16 => 36,
            _ => 0,
        }
    }
}

impl fmt::Display for AndroidVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Android {}", self.0)
    }
}

impl TryFrom<u8> for AndroidVersion {
    type Error = CoreError;

    fn try_from(major: u8) -> Result<Self, Self::Error> {
        Self::new(major)
    }
}

impl From<AndroidVersion> for u8 {
    fn from(version: AndroidVersion) -> Self {
        version.0
    }
}

/// A validated identifier for a virtual machine.
///
/// Identifiers use 1 to 63 ASCII letters, digits, hyphens, or underscores and
/// must start with a letter or digit. Windows device names such as `CON` and
/// `NUL` are rejected so that the same identifier is safe in file names on
/// every supported host.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VmId(String);

impl VmId {
    /// The maximum identifier length in bytes.
    pub const MAX_LEN: usize = 63;
    const RESERVED_NAMES: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];

    /// Validates and creates a VM identifier.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidVmId`] when the value breaks a naming rule.
    pub fn new(value: &str) -> Result<Self, CoreError> {
        if value.is_empty() {
            return Err(Self::invalid(value, "the identifier must not be empty"));
        }
        if value.len() > Self::MAX_LEN {
            return Err(Self::invalid(
                value,
                "the identifier must be at most 63 bytes long",
            ));
        }
        if !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(Self::invalid(
                value,
                "only ASCII letters, digits, hyphens and underscores are allowed",
            ));
        }
        if !value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        {
            return Err(Self::invalid(
                value,
                "the identifier must start with a letter or digit",
            ));
        }
        if Self::RESERVED_NAMES
            .iter()
            .any(|reserved| value.eq_ignore_ascii_case(reserved))
        {
            return Err(Self::invalid(
                value,
                "the identifier is a reserved Windows device name",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    /// Returns the identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn invalid(value: &str, reason: &'static str) -> CoreError {
        CoreError::InvalidVmId {
            value: value.to_owned(),
            reason,
        }
    }
}

impl fmt::Display for VmId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for VmId {
    type Err = CoreError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

impl Serialize for VmId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for VmId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(&value).map_err(serde::de::Error::custom)
    }
}

/// The lifecycle state of a virtual machine.
///
/// A virtual machine moves from `Created` to `Starting`, then to `Running`
/// only after the backend confirms the running state. A crash moves a running
/// or paused VM to `Failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VmState {
    /// The VM is configured but has not started.
    Created,
    /// The backend process is launching and has not yet been confirmed.
    Starting,
    /// The backend confirmed that the VM is running.
    Running,
    /// The backend confirmed that the VM is paused.
    Paused,
    /// A stop was requested and the backend has not yet confirmed exit.
    Stopping,
    /// The backend exited after a normal stop.
    Stopped,
    /// The VM stopped because of a start failure, crash, or failed stop.
    Failed,
}

impl VmState {
    /// Reports whether moving from this state to `next` is valid.
    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Created, Self::Starting)
                | (
                    Self::Starting,
                    Self::Running | Self::Stopping | Self::Failed
                )
                | (Self::Running, Self::Paused | Self::Stopping | Self::Failed)
                | (Self::Paused, Self::Running | Self::Stopping | Self::Failed)
                | (Self::Stopping, Self::Stopped | Self::Failed)
                | (Self::Stopped, Self::Starting)
                | (Self::Failed, Self::Starting | Self::Stopped)
        )
    }

    /// Applies a state transition.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidStateTransition`] when the transition is not
    /// allowed. The caller must not change the stored state in that case.
    pub const fn transition(self, next: Self) -> Result<Self, CoreError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(CoreError::InvalidStateTransition {
                from: self,
                to: next,
            })
        }
    }

    /// Reports whether the VM has a backend process that should be supervised.
    #[must_use]
    pub const fn has_active_backend(self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Running | Self::Paused | Self::Stopping
        )
    }
}

impl fmt::Display for VmState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Created => "created",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_versions_cover_the_supported_range() {
        for major in AndroidVersion::MIN_SUPPORTED..=AndroidVersion::MAX_SUPPORTED {
            let version = AndroidVersion::new(major).expect("version in range");
            assert_eq!(version.major(), major);
            assert!(version.api_level() >= 29);
        }
        assert_eq!(
            AndroidVersion::new(16).map(AndroidVersion::api_level),
            Ok(36)
        );
        assert!(AndroidVersion::new(9).is_err());
        assert!(AndroidVersion::new(17).is_err());
    }

    #[test]
    fn vm_state_accepts_normal_lifecycle() {
        let state = VmState::Created;
        let state = state.transition(VmState::Starting).expect("start allowed");
        let state = state.transition(VmState::Running).expect("run allowed");
        let state = state.transition(VmState::Paused).expect("pause allowed");
        let state = state.transition(VmState::Running).expect("resume allowed");
        let state = state.transition(VmState::Stopping).expect("stop allowed");
        let state = state.transition(VmState::Stopped).expect("stopped allowed");
        assert_eq!(state, VmState::Stopped);
    }

    #[test]
    fn vm_state_rejects_invalid_or_repeated_transitions() {
        assert!(VmState::Created.transition(VmState::Running).is_err());
        assert!(VmState::Running.transition(VmState::Running).is_err());
        assert!(VmState::Stopped.transition(VmState::Paused).is_err());
        assert!(VmState::Failed.transition(VmState::Running).is_err());
    }

    #[test]
    fn vm_state_allows_recovery_from_failure() {
        let state = VmState::Running
            .transition(VmState::Failed)
            .expect("crash allowed");
        let state = state
            .transition(VmState::Starting)
            .expect("restart allowed");
        assert_eq!(state, VmState::Starting);
    }

    #[test]
    fn active_backend_states_are_explicit() {
        assert!(VmState::Starting.has_active_backend());
        assert!(VmState::Running.has_active_backend());
        assert!(VmState::Paused.has_active_backend());
        assert!(VmState::Stopping.has_active_backend());
        assert!(!VmState::Created.has_active_backend());
        assert!(!VmState::Stopped.has_active_backend());
        assert!(!VmState::Failed.has_active_backend());
    }
}
