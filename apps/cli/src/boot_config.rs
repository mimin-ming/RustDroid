//! Mapping from a verified Android image, its storage root, and a device
//! profile into a [`QemuBackendConfig`] that can boot under QEMU.
//!
//! This module is the composition point for M5: it resolves image file paths,
//! creates the writable qcow2 overlay for user data, and assembles the typed
//! QEMU configuration. It does not start QEMU or detect boot completion.

use std::path::{Path, PathBuf};

use rustdroid_android::{ImageFileRole, ImageMetadata};
use rustdroid_core::{CpuArchitecture, VmId};
use rustdroid_device::DeviceProfile;
use rustdroid_qemu::{DisplayMode, DriveFormat, DriveSpec, QemuBackendConfig, QemuTimeouts};
use rustdroid_storage::{ManagedImagePaths, StorageError, StorageRoot, create_qcow2_overlay};
use thiserror::Error;

/// Errors returned while building a boot configuration.
#[derive(Debug, Error)]
pub enum BootConfigError {
    /// The image is missing a required boot file.
    #[error("image is missing a required boot file: {0}")]
    MissingBootFile(ImageFileRole),
    /// The device profile is incompatible with the image.
    #[error("device profile is incompatible with the image: {0}")]
    IncompatibleDevice(String),
    /// A storage operation failed.
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// Optional inputs for [`build_qemu_backend_config`].
#[derive(Debug, Clone, Default)]
pub struct BootConfigOptions {
    /// Host-side display transport.
    pub display: DisplayMode,
    /// Overrides the default machine type for the image architecture.
    pub machine: Option<String>,
    /// An explicit QEMU executable path. When `None`, `PATH` is searched.
    pub qemu_path: Option<PathBuf>,
    /// Timeouts for discovery, QMP, and shutdown.
    pub timeouts: QemuTimeouts,
    /// File that receives the serial console. Enables console boot detection.
    pub console_log: Option<PathBuf>,
    /// Overrides the default kernel command line.
    pub kernel_cmdline: Option<String>,
}

fn default_machine_for_arch(arch: CpuArchitecture) -> Option<String> {
    match arch {
        CpuArchitecture::X86_64 => Some("q35".to_owned()),
        CpuArchitecture::Aarch64 => Some("virt".to_owned()),
    }
}

fn default_android_cmdline(arch: CpuArchitecture, with_console: bool) -> &'static str {
    match (arch, with_console) {
        (CpuArchitecture::X86_64, true) => {
            "console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8 printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyS0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        }
        (CpuArchitecture::X86_64, false) => {
            "printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyS0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        }
        (CpuArchitecture::Aarch64, true) => {
            "console=ttyAMA0,115200n8 earlycon=pl011,0x9000000 printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyAMA0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        }
        (CpuArchitecture::Aarch64, false) => {
            "printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyAMA0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        }
    }
}

fn default_cpu_for_arch(arch: CpuArchitecture) -> Option<String> {
    match arch {
        // The QEMU `virt` machine defaults to a 32-bit CPU on older QEMU
        // releases. `max` selects a 64-bit CPU with the available features.
        CpuArchitecture::X86_64 => None,
        CpuArchitecture::Aarch64 => Some("max".to_owned()),
    }
}

fn drive_format_for_path(path: &Path) -> DriveFormat {
    if path
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("qcow2"))
    {
        DriveFormat::Qcow2
    } else {
        DriveFormat::Raw
    }
}

/// Builds a [`QemuBackendConfig`] from an image, storage root, and device
/// profile.
///
/// The kernel and ramdisk are resolved relative to the managed image
/// directory. System and vendor images are attached read-only. A writable
/// qcow2 overlay is created (or reused) for the data image under
/// `root/data/<image_id>/<vm_id>/`.
///
/// # Errors
///
/// Returns [`BootConfigError`] when the image lacks a required boot file,
/// the device profile is incompatible, or a storage operation fails.
pub fn build_qemu_backend_config(
    metadata: &ImageMetadata,
    storage_root: &StorageRoot,
    device: &DeviceProfile,
    vm_id: &VmId,
    options: &BootConfigOptions,
) -> Result<QemuBackendConfig, BootConfigError> {
    device
        .require_compatible_arch(metadata.arch)
        .map_err(|error| BootConfigError::IncompatibleDevice(error.to_string()))?;

    let require = |role: ImageFileRole| {
        metadata
            .file_for_role(role)
            .ok_or(BootConfigError::MissingBootFile(role))
    };
    let kernel_file = require(ImageFileRole::Kernel)?;
    let ramdisk_file = require(ImageFileRole::Ramdisk)?;
    let system_file = require(ImageFileRole::System)?;
    let data_file = require(ImageFileRole::Data)?;

    let paths = ManagedImagePaths::for_image(storage_root, metadata.id.as_str())?;
    let image_dir = paths.image_dir;
    let kernel = image_dir.join(&kernel_file.path);
    let ramdisk = image_dir.join(&ramdisk_file.path);

    let mut drives = Vec::new();
    let system_path = image_dir.join(&system_file.path);
    drives.push(DriveSpec {
        format: drive_format_for_path(&system_path),
        path: system_path,
        read_only: true,
        pci_address: Some(1),
    });
    if let Some(vendor_file) = metadata.file_for_role(ImageFileRole::Vendor) {
        let vendor_path = image_dir.join(&vendor_file.path);
        drives.push(DriveSpec {
            format: drive_format_for_path(&vendor_path),
            path: vendor_path,
            read_only: true,
            pci_address: None,
        });
    }

    let base_data = image_dir.join(&data_file.path);
    let overlay_path = paths.data_dir.join(vm_id.as_str()).join("userdata.qcow2");
    if !overlay_path.exists() {
        create_qcow2_overlay(&base_data, &overlay_path)?;
    }
    drives.push(DriveSpec {
        path: overlay_path,
        format: DriveFormat::Qcow2,
        read_only: false,
        pci_address: None,
    });

    let kernel_cmdline = options.kernel_cmdline.clone().or_else(|| {
        Some(default_android_cmdline(metadata.arch, options.console_log.is_some()).to_owned())
    });

    Ok(QemuBackendConfig {
        qemu_path: options.qemu_path.clone(),
        machine: options
            .machine
            .clone()
            .or_else(|| default_machine_for_arch(metadata.arch)),
        cpu: default_cpu_for_arch(metadata.arch),
        memory_mb: device.memory_mb,
        vcpu_count: device.vcpu_count,
        kernel: Some(kernel),
        ramdisk: Some(ramdisk),
        kernel_cmdline,
        serial_log: options.console_log.clone(),
        drives,
        display: options.display,
        timeouts: options.timeouts,
    })
}
