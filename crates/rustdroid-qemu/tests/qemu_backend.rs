//! Integration tests for QEMU discovery, QMP control, and the VM lifecycle.

use std::{path::PathBuf, time::Duration};

use rustdroid_core::{CpuArchitecture, HostPlatform, VirtualizationBackend, VmId, VmState};
use rustdroid_hypervisor::{CapabilityState, CompatibilityReport, VirtualizationCapability};
use rustdroid_qemu::{QemuBackend, QemuBackendConfig, QemuTimeouts, discover_qemu_in};
use rustdroid_vm::{BackendStatus, VmBackend, VmController, VmError, VmLaunch, VmStartRequest};

fn fake_qemu_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rustdroid-fake-qemu"))
}

fn timeouts() -> QemuTimeouts {
    QemuTimeouts {
        version: Duration::from_secs(2),
        connect: Duration::from_millis(600),
        command: Duration::from_millis(400),
        shutdown: Duration::from_millis(300),
    }
}

fn config() -> QemuBackendConfig {
    QemuBackendConfig {
        qemu_path: Some(fake_qemu_path()),
        machine: None,
        cpu: None,
        memory_mb: 128,
        vcpu_count: 4,
        kernel: None,
        ramdisk: None,
        kernel_cmdline: None,
        serial_log: None,
        drives: Vec::new(),
        display: rustdroid_qemu::DisplayMode::None,
        timeouts: timeouts(),
    }
}

fn report_with_backend(backend: VirtualizationBackend) -> CompatibilityReport {
    let host = HostPlatform::current().expect("test host should be supported");
    CompatibilityReport {
        host,
        backend,
        capability: VirtualizationCapability {
            status: CapabilityState::Available,
            detail: "test capability".to_owned(),
            evidence: vec!["test evidence".to_owned()],
            remediation: None,
        },
        supported_guest_arches: vec![host.arch],
        checks: Vec::new(),
    }
}

fn available_report() -> CompatibilityReport {
    let host = HostPlatform::current().expect("test host should be supported");
    report_with_backend(VirtualizationBackend::for_host(host.os))
}

fn start_request(vm_id: &str) -> VmStartRequest {
    let host = HostPlatform::current().expect("test host should be supported");
    VmStartRequest {
        vm_id: VmId::new(vm_id).expect("valid id"),
        guest_arch: host.arch,
        compatibility: available_report(),
    }
}

fn launch() -> VmLaunch {
    let host = HostPlatform::current().expect("test host should be supported");
    VmLaunch {
        guest_arch: host.arch,
        compatibility: available_report(),
    }
}

fn controller(vm_id: &str, config: QemuBackendConfig) -> VmController {
    VmController::new(
        VmId::new(vm_id).expect("valid id"),
        Box::new(QemuBackend::new(config)),
    )
}

#[test]
fn discovery_finds_fake_qemu_in_a_search_directory() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let directory = tempfile::tempdir().expect("temp dir");
        let binary_name = rustdroid_qemu::qemu_binary_name(CpuArchitecture::X86_64);
        let destination = directory.path().join(binary_name);
        std::fs::copy(fake_qemu_path(), &destination).expect("copy fake qemu");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&destination)
                .expect("metadata")
                .permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&destination, permissions).expect("set permissions");
        }
        let installation = discover_qemu_in(
            CpuArchitecture::X86_64,
            None,
            &[directory.path().to_path_buf()],
            &timeouts(),
        )
        .await
        .expect("discovery");
        assert_eq!(installation.path, destination);
        assert_eq!(installation.version.to_string(), "9.2.0");
        assert!(
            installation
                .version_line
                .contains("QEMU emulator version 9.2.0")
        );
        assert!(installation.file_size.is_some());
    });
}

#[tokio::test]
async fn discovery_reports_missing_and_invalid_paths() {
    let error = discover_qemu_in(
        CpuArchitecture::X86_64,
        Some(std::path::Path::new("missing-qemu-binary")),
        &[],
        &timeouts(),
    )
    .await
    .expect_err("missing explicit path");
    assert!(
        matches!(error, rustdroid_qemu::QemuError::NotAFile { .. }),
        "error: {error}"
    );

    let directory = tempfile::tempdir().expect("temp dir");
    let error = discover_qemu_in(
        CpuArchitecture::X86_64,
        Some(directory.path()),
        &[],
        &timeouts(),
    )
    .await
    .expect_err("directory is not a binary");
    assert!(
        matches!(error, rustdroid_qemu::QemuError::NotAFile { .. }),
        "error: {error}"
    );

    let error = discover_qemu_in(
        CpuArchitecture::X86_64,
        None,
        &[directory.path().to_path_buf()],
        &timeouts(),
    )
    .await
    .expect_err("not in search path");
    assert!(
        matches!(error, rustdroid_qemu::QemuError::NotFound { .. }),
        "error: {error}"
    );
}

#[tokio::test]
async fn backend_lifecycle_confirms_acceleration_and_cleans_runtime_files() {
    let mut backend = QemuBackend::new(config());
    let request = start_request("test-cleanup");
    backend.start(&request).await.expect("start");
    let runtime_dir = backend
        .runtime_directory()
        .expect("runtime directory")
        .to_path_buf();
    assert!(
        runtime_dir.exists(),
        "runtime directory should exist while running"
    );
    assert!(
        backend
            .accelerator_proof()
            .is_some_and(|proof| proof.contains("query-accelerators")),
        "proof: {:?}",
        backend.accelerator_proof()
    );
    assert_eq!(
        backend.status().await.expect("status"),
        BackendStatus::Running
    );

    backend.pause().await.expect("pause");
    assert_eq!(
        backend.status().await.expect("status"),
        BackendStatus::Paused
    );
    backend.resume().await.expect("resume");
    assert_eq!(
        backend.status().await.expect("status"),
        BackendStatus::Running
    );

    let outcome = backend.stop().await.expect("stop");
    assert_eq!(outcome.exit_code, Some(0));
    assert!(
        !runtime_dir.exists(),
        "runtime directory should be removed after stop"
    );
    assert!(backend.runtime_directory().is_none());
    match backend.status().await.expect("status after stop") {
        BackendStatus::Exited { exit_code, .. } => assert_eq!(exit_code, Some(0)),
        other => panic!("unexpected status: {other:?}"),
    }
}

#[tokio::test]
async fn controller_lifecycle_with_real_backend_reaches_stopped() {
    let vm_id = "test-normal";
    let controller = controller(vm_id, config());
    let snapshot = controller.start(launch()).await.expect("start");
    assert_eq!(snapshot.state, VmState::Running);
    assert_eq!(snapshot.vm_id.as_str(), vm_id);

    assert_eq!(
        controller.pause().await.expect("pause").state,
        VmState::Paused
    );
    assert_eq!(
        controller.resume().await.expect("resume").state,
        VmState::Running
    );
    let snapshot = controller.stop().await.expect("stop");
    assert_eq!(snapshot.state, VmState::Stopped);
    assert_eq!(snapshot.exit_code, Some(0));
    assert!(
        snapshot
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("code 0"))
    );
}

#[tokio::test]
async fn unsupported_capability_refuses_start_without_launching() {
    let host = HostPlatform::current().expect("test host should be supported");
    let mut compatibility = available_report();
    compatibility.capability.status = CapabilityState::Unavailable;
    compatibility.capability.remediation = Some("fix the host".to_owned());
    let controller = controller("test-normal", config());
    let error = controller
        .start(VmLaunch {
            guest_arch: host.arch,
            compatibility,
        })
        .await
        .expect_err("must refuse");
    assert!(
        matches!(error, VmError::CapabilityUnavailable { .. }),
        "error: {error}"
    );
    assert_eq!(
        controller.status().await.expect("status").state,
        VmState::Created
    );
}

#[tokio::test]
async fn accelerator_not_proven_by_qemu_fails_start() {
    let controller = controller("test-tcg", config());
    let error = controller.start(launch()).await.expect_err("must fail");
    let detail = match error {
        VmError::Backend(error) => error.detail,
        other => panic!("unexpected error: {other}"),
    };
    assert!(
        detail.contains("did not prove native acceleration"),
        "detail: {detail}"
    );
    assert!(detail.contains("tcg"), "detail: {detail}");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
}

#[tokio::test]
async fn legacy_query_commands_are_used_when_newer_queries_are_missing() {
    let vm_id = "test-kvmquery";
    let host = HostPlatform::current().expect("test host should be supported");
    let mut backend = QemuBackend::new(config());
    let request = VmStartRequest {
        vm_id: VmId::new(vm_id).expect("valid id"),
        guest_arch: host.arch,
        compatibility: report_with_backend(VirtualizationBackend::Kvm),
    };
    backend
        .start(&request)
        .await
        .expect("start with query-kvm fallback");
    assert!(
        backend
            .accelerator_proof()
            .is_some_and(|proof| proof.contains("query-kvm")),
        "proof: {:?}",
        backend.accelerator_proof()
    );
    backend.stop().await.expect("stop");

    let mut backend = QemuBackend::new(config());
    let request = VmStartRequest {
        vm_id: VmId::new("test-accelquery").expect("valid id"),
        guest_arch: host.arch,
        compatibility: available_report(),
    };
    backend
        .start(&request)
        .await
        .expect("start with query-accelerator fallback");
    assert!(
        backend
            .accelerator_proof()
            .is_some_and(|proof| proof.contains("query-accelerator")),
        "proof: {:?}",
        backend.accelerator_proof()
    );
    backend.stop().await.expect("stop");
}

#[tokio::test]
async fn hanging_qmp_greeting_times_out_and_fails_start() {
    let controller = controller("test-hanggreet", config());
    let error = controller.start(launch()).await.expect_err("must fail");
    let detail = match error {
        VmError::Backend(error) => error.detail,
        other => panic!("unexpected error: {other}"),
    };
    assert!(detail.contains("timed out"), "detail: {detail}");
    assert_eq!(
        controller.status().await.expect("status").state,
        VmState::Failed
    );
}

#[tokio::test]
async fn early_process_exit_includes_exit_code_and_stderr_tail() {
    let controller = controller("test-exitnow", config());
    let error = controller.start(launch()).await.expect_err("must fail");
    let detail = match error {
        VmError::Backend(error) => error.detail,
        other => panic!("unexpected error: {other}"),
    };
    assert!(detail.contains("exit code 3"), "detail: {detail}");
    assert!(
        detail.contains("fake qemu exiting early"),
        "detail: {detail}"
    );
    assert_eq!(
        controller.status().await.expect("status").state,
        VmState::Failed
    );
}

#[tokio::test]
async fn forced_crash_is_detected_as_failed_with_exit_details() {
    let controller = controller("test-crashafter", config());
    let snapshot = controller.start(launch()).await.expect("start");
    assert_eq!(snapshot.state, VmState::Running);

    let mut failed = None;
    for _ in 0..40 {
        let snapshot = controller.status().await.expect("status");
        if snapshot.state == VmState::Failed {
            failed = Some(snapshot);
            break;
        }
        assert_eq!(snapshot.state, VmState::Running);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let snapshot = failed.expect("crash must move the VM to Failed");
    assert_eq!(snapshot.exit_code, Some(9));
    let detail = snapshot.detail.as_deref().unwrap_or("");
    assert!(detail.contains("exit code 9"), "detail: {detail}");
    assert!(
        detail.contains("fake qemu crashing after start"),
        "detail: {detail}"
    );
}

#[tokio::test]
async fn stop_timeout_forces_termination_and_ends_in_failed() {
    let controller = controller("test-ignorequit", config());
    controller.start(launch()).await.expect("start");
    let error = controller.stop().await.expect_err("stop must time out");
    let detail = match error {
        VmError::Backend(error) => error.detail,
        other => panic!("unexpected error: {other}"),
    };
    assert!(detail.contains("forced termination"), "detail: {detail}");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
    assert!(
        snapshot
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("forced termination"))
    );
}

fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .creation_flags(0x0800_0000)
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }
}

#[tokio::test]
async fn forced_termination_kills_child_processes() {
    let vm_id = "test-childtree-ignorequit";
    let name = format!("rustdroid-{vm_id}");
    let pid_file = std::env::temp_dir().join(format!("{name}.pid"));
    let _ = std::fs::remove_file(&pid_file);

    let controller = controller(vm_id, config());
    controller.start(launch()).await.expect("start");

    let mut pid = None;
    for _ in 0..40 {
        if let Ok(text) = std::fs::read_to_string(&pid_file) {
            if let Ok(value) = text.trim().parse::<u32>() {
                pid = Some(value);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pid = pid.expect("fake helper child pid file");
    assert!(
        process_alive(pid),
        "helper child should be running before stop"
    );

    let error = controller.stop().await.expect_err("stop must time out");
    let detail = match error {
        VmError::Backend(error) => error.detail,
        other => panic!("unexpected error: {other}"),
    };
    assert!(detail.contains("forced termination"), "detail: {detail}");

    let mut dead = false;
    for _ in 0..60 {
        if !process_alive(pid) {
            dead = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = std::fs::remove_file(&pid_file);
    assert!(
        dead,
        "helper child process {pid} survived forced termination"
    );
}

#[test]
fn missing_kernel_image_is_rejected_before_spawn() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let mut cfg = config();
        cfg.kernel = Some(PathBuf::from("definitely-not-a-real-kernel-image"));
        let ctrl = controller("missing-kernel", cfg);
        let result = ctrl.start(launch()).await;
        let err = result.expect_err("start should fail for missing kernel");
        match err {
            rustdroid_vm::VmError::Backend(be) => {
                assert!(
                    be.detail.contains("kernel image not found"),
                    "unexpected error detail: {}",
                    be.detail
                );
            }
            other => panic!("expected Backend error, got {other:?}"),
        }
    });
}

#[test]
fn missing_drive_image_is_rejected_before_spawn() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let mut cfg = config();
        cfg.drives.push(rustdroid_qemu::DriveSpec {
            path: PathBuf::from("definitely-not-a-real-drive"),
            format: rustdroid_qemu::DriveFormat::Raw,
            read_only: false,
            pci_address: None,
        });
        let ctrl = controller("missing-drive", cfg);
        let result = ctrl.start(launch()).await;
        let err = result.expect_err("start should fail for missing drive");
        match err {
            rustdroid_vm::VmError::Backend(be) => {
                assert!(
                    be.detail.contains("drive image not found"),
                    "unexpected error detail: {}",
                    be.detail
                );
            }
            other => panic!("expected Backend error, got {other:?}"),
        }
    });
}
