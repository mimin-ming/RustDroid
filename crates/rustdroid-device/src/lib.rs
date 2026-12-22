//! Device profiles and virtual hardware definitions for RustDroid.
//!
//! A device profile describes the guest-visible hardware that RustDroid will
//! expose to an Android image. Profiles are data only; they do not start QEMU.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use rustdroid_core::CpuArchitecture;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned while validating device profiles.
#[derive(Debug, Error)]
pub enum DeviceError {
    /// A profile field is outside the supported range.
    #[error("invalid device profile {name}: {reason}")]
    InvalidProfile {
        /// The profile name.
        name: String,
        /// The validation failure.
        reason: &'static str,
    },
    /// A profile is incompatible with an image or host architecture.
    #[error("device profile {profile} is incompatible with {target}: {reason}")]
    Incompatible {
        /// The profile name.
        profile: String,
        /// The image or host being compared.
        target: String,
        /// The compatibility failure.
        reason: &'static str,
    },
}

/// A guest display configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayConfig {
    /// Display width in pixels.
    pub width: u32,
    /// Display height in pixels.
    pub height: u32,
    /// Display density in dots per inch.
    pub dpi: u32,
}

impl DisplayConfig {
    /// Validates the display configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError::InvalidProfile`] when a value is outside the
    /// supported range.
    pub fn validate(&self, name: &str) -> Result<(), DeviceError> {
        if !(320..=7680).contains(&self.width) {
            return Err(DeviceError::InvalidProfile {
                name: name.to_owned(),
                reason: "display width must be between 320 and 7680 pixels",
            });
        }
        if !(240..=4320).contains(&self.height) {
            return Err(DeviceError::InvalidProfile {
                name: name.to_owned(),
                reason: "display height must be between 240 and 4320 pixels",
            });
        }
        if !(120..=640).contains(&self.dpi) {
            return Err(DeviceError::InvalidProfile {
                name: name.to_owned(),
                reason: "display density must be between 120 and 640 dpi",
            });
        }
        Ok(())
    }
}

/// A device profile that can be bound to an Android image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceProfile {
    /// Stable profile name.
    pub name: String,
    /// Guest CPU architecture supported by this profile.
    pub guest_arch: CpuArchitecture,
    /// Number of virtual CPUs.
    pub vcpu_count: u8,
    /// Memory size in megabytes.
    pub memory_mb: u32,
    /// Guest display configuration.
    pub display: DisplayConfig,
    /// Whether the profile exposes a touchscreen.
    pub touchscreen: bool,
}

impl DeviceProfile {
    /// Creates and validates a device profile.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError::InvalidProfile`] when a field is invalid.
    pub fn new(
        name: impl Into<String>,
        guest_arch: CpuArchitecture,
        vcpu_count: u8,
        memory_mb: u32,
        display: DisplayConfig,
        touchscreen: bool,
    ) -> Result<Self, DeviceError> {
        let name = name.into();
        if name.is_empty() || name.len() > 64 {
            return Err(DeviceError::InvalidProfile {
                name,
                reason: "profile name must be 1 to 64 bytes long",
            });
        }
        if !(1..=16).contains(&vcpu_count) {
            return Err(DeviceError::InvalidProfile {
                name: name.clone(),
                reason: "virtual CPU count must be between 1 and 16",
            });
        }
        if !(512..=16384).contains(&memory_mb) {
            return Err(DeviceError::InvalidProfile {
                name: name.clone(),
                reason: "memory must be between 512 and 16384 MB",
            });
        }
        display.validate(&name)?;
        Ok(Self {
            name,
            guest_arch,
            vcpu_count,
            memory_mb,
            display,
            touchscreen,
        })
    }

    /// Reports whether this profile can run an image with the given guest
    /// architecture.
    #[must_use]
    pub fn supports_guest_arch(&self, guest_arch: CpuArchitecture) -> bool {
        self.guest_arch == guest_arch
    }

    /// Checks that this profile is compatible with a guest architecture.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError::Incompatible`] when the architectures differ.
    pub fn require_compatible_arch(&self, guest_arch: CpuArchitecture) -> Result<(), DeviceError> {
        if self.supports_guest_arch(guest_arch) {
            Ok(())
        } else {
            Err(DeviceError::Incompatible {
                profile: self.name.clone(),
                target: guest_arch.to_string(),
                reason: "the profile guest architecture does not match the image",
            })
        }
    }

    /// A generic phone-like profile for the requested architecture.
    #[must_use]
    pub fn generic(guest_arch: CpuArchitecture) -> Self {
        Self {
            name: format!("generic-{}", guest_arch.target_name()),
            guest_arch,
            vcpu_count: 4,
            memory_mb: 4096,
            display: DisplayConfig {
                width: 1080,
                height: 2400,
                dpi: 420,
            },
            touchscreen: true,
        }
    }
}

/// A small catalog of device profiles.
#[derive(Debug, Default, Clone)]
pub struct DeviceCatalog {
    profiles: BTreeMap<String, DeviceProfile>,
}

impl DeviceCatalog {
    /// Creates an empty catalog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a profile if its name is not already present.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError::InvalidProfile`] when a profile with the same name
    /// already exists.
    pub fn add(&mut self, profile: DeviceProfile) -> Result<(), DeviceError> {
        if self.profiles.contains_key(&profile.name) {
            return Err(DeviceError::InvalidProfile {
                name: profile.name,
                reason: "a profile with this name already exists",
            });
        }
        self.profiles.insert(profile.name.clone(), profile);
        Ok(())
    }

    /// Returns the profile with the given name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DeviceProfile> {
        self.profiles.get(name)
    }

    /// Returns all profiles.
    #[must_use]
    pub fn all(&self) -> Vec<&DeviceProfile> {
        self.profiles.values().collect()
    }

    /// Returns profiles compatible with the given guest architecture.
    #[must_use]
    pub fn compatible_with(&self, guest_arch: CpuArchitecture) -> Vec<&DeviceProfile> {
        self.profiles
            .values()
            .filter(|profile| profile.supports_guest_arch(guest_arch))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_profile_is_valid() {
        let profile = DeviceProfile::generic(CpuArchitecture::X86_64);
        assert_eq!(profile.vcpu_count, 4);
        assert!(profile.supports_guest_arch(CpuArchitecture::X86_64));
        assert!(!profile.supports_guest_arch(CpuArchitecture::Aarch64));
    }

    #[test]
    fn catalog_rejects_duplicate_names() {
        let mut catalog = DeviceCatalog::new();
        let profile = DeviceProfile::generic(CpuArchitecture::X86_64);
        catalog.add(profile.clone()).expect("first add");
        assert!(catalog.add(profile).is_err());
        assert_eq!(catalog.all().len(), 1);
    }

    #[test]
    fn display_validation_rejects_bad_values() {
        let display = DisplayConfig {
            width: 100,
            height: 2400,
            dpi: 420,
        };
        assert!(display.validate("bad").is_err());
    }
}
