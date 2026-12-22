//! Typed QEMU launch argument construction without a shell.

use crate::error::QemuError;
use rustdroid_core::{CpuArchitecture, VirtualizationBackend, VmId};
use std::path::{Path, PathBuf};

/// Host-side display transport for a VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    /// Headless: no display transport.
    #[default]
    None,
    /// VNC on the loopback address.
    Vnc {
        /// TCP port on `127.0.0.1`, in `5900..=5999`. QEMU receives this as
        /// display number `port - 5900` (`-vnc 127.0.0.1:<display>`).
        port: u16,
    },
}

/// The on-disk format of a QEMU drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveFormat {
    /// A raw disk image.
    Raw,
    /// A QEMU qcow2 image.
    Qcow2,
}

impl DriveFormat {
    /// The QEMU format name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Qcow2 => "qcow2",
        }
    }
}

/// One drive passed to QEMU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveSpec {
    /// Path to the image file.
    pub path: PathBuf,
    /// Image format.
    pub format: DriveFormat,
    /// Whether the drive is read-only.
    pub read_only: bool,
    /// Optional PCI slot (`addr=0xN`) for a pinned `virtio-blk-pci` device.
    pub pci_address: Option<u8>,
}

/// Returns the architecture-specific QEMU system binary name.
#[must_use]
pub fn qemu_binary_name(guest_arch: CpuArchitecture) -> String {
    let stem = match guest_arch {
        CpuArchitecture::X86_64 => "qemu-system-x86_64",
        CpuArchitecture::Aarch64 => "qemu-system-aarch64",
    };
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

/// Inputs for [`build_qemu_args`].
#[derive(Debug, Clone, Copy)]
pub struct QemuLaunchSpec<'a> {
    /// Optional QEMU machine type.
    pub machine: Option<&'a str>,
    /// Optional QEMU CPU model (`-cpu`).
    pub cpu: Option<&'a str>,
    /// Guest memory in MiB.
    pub memory_mb: u32,
    /// Number of virtual CPUs.
    pub vcpu_count: u8,
    /// Kernel image path.
    pub kernel: Option<&'a Path>,
    /// Initial ramdisk path.
    pub ramdisk: Option<&'a Path>,
    /// Kernel command line (`-append`).
    pub append: Option<&'a str>,
    /// File that receives the serial console (`-serial file:`).
    pub serial_log: Option<&'a Path>,
    /// Drives to attach.
    pub drives: &'a [DriveSpec],
    /// Host-side display transport.
    pub display: DisplayMode,
}

/// Builds the explicit QEMU launch argument list.
///
/// The accelerator is always passed as `-accel whpx`, `-accel kvm`, or
/// `-accel hvf`. There is no argument for TCG or software emulation. The VM
/// starts paused with `-S` so the controller can connect to QMP first.
///
/// # Errors
///
/// Returns [`QemuError::InvalidConfig`] when memory is zero, vCPU count is
/// zero, or the QMP argument is empty.
pub fn build_qemu_args(
    vm_id: &VmId,
    accelerator: VirtualizationBackend,
    spec: &QemuLaunchSpec<'_>,
    qmp_argument: &str,
) -> Result<Vec<String>, QemuError> {
    let machine = spec.machine;
    let cpu = spec.cpu;
    let memory_mb = spec.memory_mb;
    let vcpu_count = spec.vcpu_count;
    let kernel = spec.kernel;
    let ramdisk = spec.ramdisk;
    let drives = spec.drives;
    let display = spec.display;
    if memory_mb == 0 {
        return Err(QemuError::InvalidConfig {
            message: "memory_mb must be greater than zero".to_owned(),
        });
    }
    if vcpu_count == 0 {
        return Err(QemuError::InvalidConfig {
            message: "vcpu_count must be greater than zero".to_owned(),
        });
    }
    if qmp_argument.is_empty() {
        return Err(QemuError::InvalidConfig {
            message: "QMP argument must not be empty".to_owned(),
        });
    }
    let accel = accelerator.qemu_accelerator_name();
    let mut args = Vec::new();
    if let Some(machine) = machine {
        args.push("-machine".to_owned());
        args.push(machine.to_owned());
    }
    if let Some(cpu) = cpu {
        args.push("-cpu".to_owned());
        args.push(cpu.to_owned());
    }
    args.push("-accel".to_owned());
    args.push(accel.to_owned());
    args.push("-smp".to_owned());
    args.push(format!("{vcpu_count}"));
    args.push("-m".to_owned());
    args.push(format!("{memory_mb}M"));
    if let Some(kernel) = kernel {
        args.push("-kernel".to_owned());
        args.push(kernel.display().to_string());
    }
    if let Some(ramdisk) = ramdisk {
        args.push("-initrd".to_owned());
        args.push(ramdisk.display().to_string());
    }
    // -append is only emitted when a kernel is present alongside an append string;
    // a standalone -append without a kernel is meaningless.
    if let (Some(_), Some(append)) = (kernel, spec.append) {
        args.push("-append".to_owned());
        args.push(append.to_owned());
    }
    if let Some(serial_log) = spec.serial_log {
        args.push("-serial".to_owned());
        args.push(format!("file:{}", serial_log.display()));
    }
    for (index, drive) in drives.iter().enumerate() {
        if let Some(address) = drive.pci_address {
            let id = format!("rustdroid-drive-{index}");
            args.push("-drive".to_owned());
            args.push(format!(
                "file={},format={},if=none,id={}{}",
                drive.path.display(),
                drive.format.as_str(),
                id,
                if drive.read_only { ",readonly=on" } else { "" }
            ));
            args.push("-device".to_owned());
            args.push(format!("virtio-blk-pci,drive={id},addr=0x{address:x}"));
        } else {
            args.push("-drive".to_owned());
            args.push(format!(
                "file={},format={},if=virtio{}",
                drive.path.display(),
                drive.format.as_str(),
                if drive.read_only { ",readonly=on" } else { "" }
            ));
        }
    }
    match display {
        DisplayMode::None => {
            args.push("-display".to_owned());
            args.push("none".to_owned());
        }
        DisplayMode::Vnc { port } => {
            // QEMU's `-vnc host:N` takes a display number, and the TCP port is
            // 5900 + N. Reject values that cannot map to a loopback VNC port.
            let Some(display) = port.checked_sub(5900).filter(|display| *display <= 99) else {
                return Err(QemuError::InvalidConfig {
                    message: format!("VNC port must be in 5900..=5999, got {port}"),
                });
            };
            // `-nodefaults` removes the default VGA device, so add one back.
            args.push("-device".to_owned());
            args.push("VGA".to_owned());
            args.push("-vnc".to_owned());
            args.push(format!("127.0.0.1:{display}"));
        }
    }
    args.push("-nodefaults".to_owned());
    args.push("-S".to_owned());
    args.push("-qmp".to_owned());
    args.push(qmp_argument.to_owned());
    args.push("-name".to_owned());
    args.push(format!("rustdroid-{vm_id}"));
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_backend_passes_its_native_accelerator_and_never_tcg() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        for (backend, name) in [
            (VirtualizationBackend::Whpx, "whpx"),
            (VirtualizationBackend::Kvm, "kvm"),
            (VirtualizationBackend::HypervisorFramework, "hvf"),
        ] {
            let spec = QemuLaunchSpec {
                machine: Some("none"),
                cpu: None,
                memory_mb: 128,
                vcpu_count: 4,
                kernel: None,
                ramdisk: None,
                drives: &[],
                display: DisplayMode::None,
                append: None,
                serial_log: None,
            };
            let args = build_qemu_args(
                &vm_id,
                backend,
                &spec,
                "unix:/tmp/qmp.sock,server=on,wait=off",
            )
            .expect("valid args");
            let accel_index = args.iter().position(|arg| arg == "-accel").expect("-accel");
            assert_eq!(args[accel_index + 1], name);
            assert!(!args.iter().any(|arg| arg.eq_ignore_ascii_case("tcg")));
            assert!(args.contains(&"-S".to_owned()));
            assert!(args.contains(&"-nodefaults".to_owned()));
            assert!(args.contains(&"rustdroid-test-vm".to_owned()));
            assert!(args.windows(2).any(|pair| pair == ["-machine", "none"]));
        }
    }

    #[test]
    fn zero_memory_and_empty_qmp_argument_are_rejected() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        let spec = QemuLaunchSpec {
            machine: None,
            cpu: None,
            memory_mb: 0,
            vcpu_count: 4,
            kernel: None,
            ramdisk: None,
            drives: &[],
            display: DisplayMode::None,
            append: None,
            serial_log: None,
        };
        let error = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
            .expect_err("zero memory must fail");
        assert!(matches!(error, QemuError::InvalidConfig { .. }));
        let spec = QemuLaunchSpec {
            machine: None,
            cpu: None,
            memory_mb: 128,
            vcpu_count: 4,
            kernel: None,
            ramdisk: None,
            drives: &[],
            display: DisplayMode::None,
            append: None,
            serial_log: None,
        };
        let error = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "")
            .expect_err("empty qmp must fail");
        assert!(matches!(error, QemuError::InvalidConfig { .. }));
    }

    #[test]
    fn kernel_ramdisk_drives_and_display_are_rendered() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        let drives = vec![
            DriveSpec {
                path: PathBuf::from("/tmp/system.img"),
                format: DriveFormat::Raw,
                read_only: true,
                pci_address: Some(1),
            },
            DriveSpec {
                path: PathBuf::from("/tmp/data.qcow2"),
                format: DriveFormat::Qcow2,
                read_only: false,
                pci_address: None,
            },
        ];
        let spec = QemuLaunchSpec {
            machine: Some("q35"),
            cpu: Some("max"),
            memory_mb: 256,
            vcpu_count: 2,
            kernel: Some(Path::new("/tmp/kernel")),
            ramdisk: Some(Path::new("/tmp/ramdisk")),
            append: Some("console=ttyS0"),
            serial_log: Some(Path::new("/tmp/console.log")),
            drives: &drives,
            display: DisplayMode::Vnc { port: 5900 },
        };
        let args = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
            .expect("valid args");
        assert!(args.windows(2).any(|p| p == ["-kernel", "/tmp/kernel"]));
        assert!(args.windows(2).any(|p| p == ["-initrd", "/tmp/ramdisk"]));
        assert!(args.windows(2).any(|p| p == ["-append", "console=ttyS0"]));
        assert!(args.windows(2).any(|p| p == ["-cpu", "max"]));
        assert!(
            args.windows(2)
                .any(|p| p == ["-serial", "file:/tmp/console.log"])
        );
        assert!(args.windows(2).any(|p| p == ["-smp", "2"]));
        assert!(
            args.iter()
                .any(|a| a.contains("system.img") && a.contains("readonly=on"))
        );
        assert!(
            args.windows(2)
                .any(|p| p == ["-device", "virtio-blk-pci,drive=rustdroid-drive-0,addr=0x1"])
        );
        assert!(
            args.iter()
                .any(|a| a.contains("data.qcow2") && a.contains("format=qcow2"))
        );
        assert!(args.windows(2).any(|p| p == ["-device", "VGA"]));
        assert!(args.windows(2).any(|p| p == ["-vnc", "127.0.0.1:0"]));
    }

    #[test]
    fn vnc_tcp_port_is_converted_to_a_qemu_display_number() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        let spec = QemuLaunchSpec {
            machine: None,
            cpu: None,
            memory_mb: 128,
            vcpu_count: 1,
            kernel: None,
            ramdisk: None,
            drives: &[],
            display: DisplayMode::Vnc { port: 5901 },
            append: None,
            serial_log: None,
        };
        let args = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
            .expect("valid args");
        assert!(args.windows(2).any(|p| p == ["-vnc", "127.0.0.1:1"]));

        for port in [0, 5899, 6000] {
            let spec = QemuLaunchSpec {
                display: DisplayMode::Vnc { port },
                ..spec
            };
            let error =
                build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
                    .expect_err("out-of-range VNC port must fail");
            assert!(
                matches!(error, QemuError::InvalidConfig { .. }),
                "port {port}"
            );
        }
    }

    #[test]
    fn zero_vcpu_count_is_rejected() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        let spec = QemuLaunchSpec {
            machine: None,
            cpu: None,
            memory_mb: 128,
            vcpu_count: 0,
            kernel: None,
            ramdisk: None,
            drives: &[],
            display: DisplayMode::None,
            append: None,
            serial_log: None,
        };
        let error = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
            .expect_err("zero vcpu must fail");
        assert!(matches!(error, QemuError::InvalidConfig { .. }));
    }

    #[test]
    fn headless_display_uses_display_none() {
        let vm_id = VmId::new("test-vm").expect("valid id");
        let spec = QemuLaunchSpec {
            machine: None,
            cpu: None,
            memory_mb: 128,
            vcpu_count: 1,
            kernel: None,
            ramdisk: None,
            drives: &[],
            display: DisplayMode::None,
            append: None,
            serial_log: None,
        };
        let args = build_qemu_args(&vm_id, VirtualizationBackend::Kvm, &spec, "tcp:127.0.0.1:1")
            .expect("valid args");
        assert!(args.windows(2).any(|p| p == ["-display", "none"]));
        assert!(!args.iter().any(|a| a == "-vnc"));
    }
}
