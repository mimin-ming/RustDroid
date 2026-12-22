//! Integration tests for the M5 boot mapping.

use rustdroid_android::{ImageFile, ImageFormat, ImageId, ImageMetadata};
use rustdroid_cli::boot_config::*;
use rustdroid_core::{AndroidVersion, CpuArchitecture, VmId};
use rustdroid_device::DeviceProfile;
use rustdroid_storage::StorageRoot;
use std::fs;
use tempfile::tempdir;

fn make_image(root: &StorageRoot) -> ImageMetadata {
    let dir = root.path().join("images").join("test-image");
    fs::create_dir_all(&dir).expect("dir");
    for name in ["kernel", "ramdisk.img", "system.img", "userdata.img"] {
        fs::write(dir.join(name), b"data").expect("write");
    }
    ImageMetadata {
        id: ImageId::new("test-image").expect("id"),
        name: "test".to_owned(),
        android_version: AndroidVersion::new(12).expect("ver"),
        arch: CpuArchitecture::X86_64,
        format: ImageFormat::Raw,
        source: "user".to_owned(),
        files: vec![
            ImageFile {
                path: "kernel".into(),
                size: 4,
                sha256: "0".repeat(64),
                role: rustdroid_android::ImageFileRole::Kernel,
            },
            ImageFile {
                path: "ramdisk.img".into(),
                size: 4,
                sha256: "0".repeat(64),
                role: rustdroid_android::ImageFileRole::Ramdisk,
            },
            ImageFile {
                path: "system.img".into(),
                size: 4,
                sha256: "0".repeat(64),
                role: rustdroid_android::ImageFileRole::System,
            },
            ImageFile {
                path: "userdata.img".into(),
                size: 4,
                sha256: "0".repeat(64),
                role: rustdroid_android::ImageFileRole::Data,
            },
        ],
        total_size: 16,
    }
}

#[test]
fn maps_image_to_config_and_creates_overlay() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let metadata = make_image(&root);
    let device = DeviceProfile::generic(CpuArchitecture::X86_64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let config = build(&metadata, &root, &device, &vm_id).expect("config");
    assert!(config.kernel.as_ref().unwrap().ends_with("kernel"));
    assert!(config.ramdisk.as_ref().unwrap().ends_with("ramdisk.img"));
    assert_eq!(config.memory_mb, 4096);
    assert_eq!(config.vcpu_count, 4);
    assert_eq!(config.machine.as_deref(), Some("q35"));
    assert_eq!(config.drives.len(), 2);
    assert!(config.drives[0].read_only);
    assert!(!config.drives[1].read_only);
    assert_eq!(config.drives[1].format, rustdroid_qemu::DriveFormat::Qcow2);
    assert!(config.drives[1].path.exists());
    assert!(config.serial_log.is_none());
    assert_eq!(
        config.kernel_cmdline.as_deref(),
        Some(
            "printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyS0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        )
    );
    assert_eq!(config.drives[0].pci_address, Some(1));
}

#[test]
fn reuses_existing_overlay() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let metadata = make_image(&root);
    let device = DeviceProfile::generic(CpuArchitecture::X86_64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let config1 = build(&metadata, &root, &device, &vm_id).expect("c1");
    let overlay = config1.drives[1].path.clone();
    let mtime1 = fs::metadata(&overlay)
        .expect("meta")
        .modified()
        .expect("mtime");
    std::thread::sleep(std::time::Duration::from_millis(10));
    let config2 = build(&metadata, &root, &device, &vm_id).expect("c2");
    let mtime2 = fs::metadata(&config2.drives[1].path)
        .expect("meta")
        .modified()
        .expect("mtime");
    assert_eq!(mtime1, mtime2, "overlay should be reused, not recreated");
}

#[test]
fn rejects_missing_boot_role() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let mut metadata = make_image(&root);
    metadata
        .files
        .retain(|f| f.role != rustdroid_android::ImageFileRole::Kernel);
    let device = DeviceProfile::generic(CpuArchitecture::X86_64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let result = build(&metadata, &root, &device, &vm_id);
    assert!(result.is_err());
}

#[test]
fn rejects_incompatible_device() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let metadata = make_image(&root);
    let device = DeviceProfile::generic(CpuArchitecture::Aarch64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let result = build(&metadata, &root, &device, &vm_id);
    assert!(result.is_err());
}

#[test]
fn console_log_sets_serial_log_and_default_cmdline() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let metadata = make_image(&root);
    let device = DeviceProfile::generic(CpuArchitecture::X86_64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let console_log = managed.path().join("console.log");
    let options = BootConfigOptions {
        console_log: Some(console_log.clone()),
        ..BootConfigOptions::default()
    };
    let config =
        build_qemu_backend_config(&metadata, &root, &device, &vm_id, &options).expect("config");
    assert_eq!(config.serial_log.as_deref(), Some(console_log.as_path()));
    assert_eq!(
        config.kernel_cmdline.as_deref(),
        Some(
            "console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8 printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyS0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        )
    );
    assert!(config.cpu.is_none());
    let args = rustdroid_qemu::build_qemu_args(
        &vm_id,
        rustdroid_core::VirtualizationBackend::Whpx,
        &rustdroid_qemu::QemuLaunchSpec {
            machine: config.machine.as_deref(),
            cpu: config.cpu.as_deref(),
            memory_mb: config.memory_mb,
            vcpu_count: config.vcpu_count,
            kernel: config.kernel.as_deref(),
            ramdisk: config.ramdisk.as_deref(),
            append: config.kernel_cmdline.as_deref(),
            serial_log: config.serial_log.as_deref(),
            drives: &config.drives,
            display: config.display,
        },
        "tcp:127.0.0.1:1",
    )
    .expect("args");
    assert!(
        args.windows(2)
            .any(|p| p == ["-device", "virtio-blk-pci,drive=rustdroid-drive-0,addr=0x1"]),
        "system drive must be pinned at PCI slot 1: {args:?}"
    );
    assert!(
        config
            .kernel_cmdline
            .as_deref()
            .is_some_and(|cmdline| cmdline.contains("0000:00:01.0"))
    );
}

#[test]
fn aarch64_uses_virt_console_and_cpu_model() {
    let managed = tempdir().expect("managed");
    let root = StorageRoot::new(managed.path()).expect("root");
    root.create().expect("create");
    let mut metadata = make_image(&root);
    metadata.arch = CpuArchitecture::Aarch64;
    let device = DeviceProfile::generic(CpuArchitecture::Aarch64);
    let vm_id = VmId::new("vm1").expect("vmid");
    let console_log = managed.path().join("console.log");
    let options = BootConfigOptions {
        console_log: Some(console_log),
        ..BootConfigOptions::default()
    };
    let config =
        build_qemu_backend_config(&metadata, &root, &device, &vm_id, &options).expect("config");
    assert_eq!(config.machine.as_deref(), Some("virt"));
    assert_eq!(
        config.kernel_cmdline.as_deref(),
        Some(
            "console=ttyAMA0,115200n8 earlycon=pl011,0x9000000 printk.devkmsg=on androidboot.hardware=ranchu qemu=1 androidboot.console=ttyAMA0 androidboot.boot_devices=pci0000:00/0000:00:01.0 androidboot.force_normal_boot=1 androidboot.selinux=permissive selinux=0 security=none"
        )
    );
    assert_eq!(config.cpu.as_deref(), Some("max"));
}

fn build(
    metadata: &rustdroid_android::ImageMetadata,
    root: &StorageRoot,
    device: &DeviceProfile,
    vm_id: &VmId,
) -> Result<rustdroid_qemu::QemuBackendConfig, BootConfigError> {
    build_qemu_backend_config(metadata, root, device, vm_id, &BootConfigOptions::default())
}
