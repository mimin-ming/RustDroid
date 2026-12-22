//! Hardware-backed QEMU smoke tests.
//!
//! These tests are skipped with a printed reason when no real QEMU binary is
//! found or the host M2 capability report is not `Available`. They do not
//! launch anything unless both conditions pass.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rustdroid_core::{CpuArchitecture, HostPlatform, VmId, VmState};
use rustdroid_hypervisor::CompatibilityReport;
use rustdroid_qemu::{QemuBackend, QemuBackendConfig, QemuTimeouts, discover_qemu};
use rustdroid_vm::{
    VmController, VmLaunch,
    boot::{BootDetectionConfig, BootOutcome, ConsoleLogChannel, detect_boot},
};

const BOOT_MARKER: &str = "VIRTUAL_DEVICE_BOOT_COMPLETED";

fn boot_fixture_dir(arch: CpuArchitecture) -> PathBuf {
    let name = match arch {
        CpuArchitecture::X86_64 => "x86_64",
        CpuArchitecture::Aarch64 => "aarch64",
    };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/boot")
        .join(name)
}

async fn host_and_qemu() -> Option<(HostPlatform, CompatibilityReport)> {
    let host = HostPlatform::current().expect("supported host");
    let compatibility = CompatibilityReport::assess_host().expect("compatibility report");
    if !compatibility.is_available() {
        eprintln!(
            "SKIPPED: virtualization capability is {:?}: {}",
            compatibility.capability.status, compatibility.capability.detail
        );
        return None;
    }
    let timeouts = QemuTimeouts::default();
    if let Err(error) = discover_qemu(host.arch, None, &timeouts).await {
        eprintln!("SKIPPED: no usable QEMU binary: {error}");
        return None;
    }
    Some((host, compatibility))
}

#[tokio::test]
async fn real_qemu_lifecycle_when_host_is_available() {
    let Some((host, compatibility)) = host_and_qemu().await else {
        return;
    };

    let controller = VmController::new(
        VmId::new("m3-smoke").expect("valid id"),
        Box::new(QemuBackend::new(QemuBackendConfig {
            memory_mb: 128,
            vcpu_count: 4,
            timeouts: QemuTimeouts {
                version: Duration::from_secs(5),
                connect: Duration::from_secs(10),
                command: Duration::from_secs(10),
                shutdown: Duration::from_secs(10),
            },
            ..QemuBackendConfig::default()
        })),
    );
    let launch = VmLaunch {
        guest_arch: host.arch,
        compatibility,
    };
    let snapshot = controller.start(launch).await.expect("real QEMU start");
    assert_eq!(snapshot.state, VmState::Running);
    assert_eq!(
        controller.pause().await.expect("pause").state,
        VmState::Paused
    );
    assert_eq!(
        controller.resume().await.expect("resume").state,
        VmState::Running
    );
    assert_eq!(
        controller.stop().await.expect("stop").state,
        VmState::Stopped
    );
}

#[tokio::test]
async fn real_qemu_console_channel_detects_boot_when_host_is_available() {
    let Some((host, compatibility)) = host_and_qemu().await else {
        return;
    };

    let (machine, console_cmdline, cpu) = match host.arch {
        CpuArchitecture::X86_64 => ("q35", "console=ttyS0", None),
        CpuArchitecture::Aarch64 => ("virt", "console=ttyAMA0", Some("max".to_owned())),
    };
    let fixtures = boot_fixture_dir(host.arch);
    let temp = tempfile::tempdir().expect("temp dir");
    let serial_log = temp.path().join("console.log");

    let controller = VmController::new(
        VmId::new("m5-console-boot").expect("valid id"),
        Box::new(QemuBackend::new(QemuBackendConfig {
            machine: Some(machine.to_owned()),
            memory_mb: 256,
            vcpu_count: 1,
            cpu,
            kernel: Some(fixtures.join("vmlinuz")),
            ramdisk: Some(fixtures.join("initramfs.cpio.gz")),
            kernel_cmdline: Some(console_cmdline.to_owned()),
            serial_log: Some(serial_log.clone()),
            ..QemuBackendConfig::default()
        })),
    );
    let launch = VmLaunch {
        guest_arch: host.arch,
        compatibility,
    };
    let snapshot = controller.start(launch).await.expect("real QEMU start");
    assert_eq!(snapshot.state, VmState::Running);

    let mut channel = ConsoleLogChannel::new(serial_log);
    let boot_config = BootDetectionConfig {
        timeout: Duration::from_secs(120),
        transport_timeout: Duration::from_secs(15),
        poll_interval: Duration::from_millis(100),
        ..Default::default()
    };
    let outcome = detect_boot(&mut channel, &boot_config)
        .await
        .expect("boot detection");
    controller.stop().await.expect("stop");
    assert_eq!(
        outcome,
        BootOutcome::Completed {
            property: "console".to_owned(),
            value: BOOT_MARKER.to_owned(),
        }
    );
}
