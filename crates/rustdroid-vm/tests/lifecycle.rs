//! Controller tests with a deterministic fake backend.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use rustdroid_core::{
    CoreError, CpuArchitecture, HostPlatform, VirtualizationBackend, VmId, VmState,
};
use rustdroid_hypervisor::{CapabilityState, CompatibilityReport, VirtualizationCapability};
use rustdroid_vm::{
    BackendError, BackendStatus, StopOutcome, VmBackend, VmController, VmError, VmLaunch,
    VmStartRequest,
};

#[derive(Clone)]
struct FakeBackend {
    log: Arc<Mutex<Vec<&'static str>>>,
    start_result: Result<(), BackendError>,
    pause_result: Result<(), BackendError>,
    resume_result: Result<(), BackendError>,
    stop_result: Result<StopOutcome, BackendError>,
    status_result: Result<BackendStatus, BackendError>,
}

impl FakeBackend {
    fn new() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            start_result: Ok(()),
            pause_result: Ok(()),
            resume_result: Ok(()),
            stop_result: Ok(StopOutcome { exit_code: Some(0) }),
            status_result: Ok(BackendStatus::Running),
        }
    }

    fn log(&self) -> Arc<Mutex<Vec<&'static str>>> {
        Arc::clone(&self.log)
    }

    fn record(&self, call: &'static str) {
        self.log.lock().expect("log lock").push(call);
    }
}

#[async_trait]
impl VmBackend for FakeBackend {
    async fn start(&mut self, _request: &VmStartRequest) -> Result<(), BackendError> {
        self.record("start");
        self.start_result.clone()
    }

    async fn pause(&mut self) -> Result<(), BackendError> {
        self.record("pause");
        self.pause_result.clone()
    }

    async fn resume(&mut self) -> Result<(), BackendError> {
        self.record("resume");
        self.resume_result.clone()
    }

    async fn stop(&mut self) -> Result<StopOutcome, BackendError> {
        self.record("stop");
        self.stop_result.clone()
    }

    async fn status(&mut self) -> Result<BackendStatus, BackendError> {
        self.record("status");
        self.status_result.clone()
    }
}

fn report(status: CapabilityState, host_arch: CpuArchitecture) -> CompatibilityReport {
    let host = HostPlatform::current().expect("test host should be supported");
    CompatibilityReport {
        host: HostPlatform {
            os: host.os,
            arch: host_arch,
        },
        backend: VirtualizationBackend::for_host(host.os),
        capability: VirtualizationCapability {
            status,
            detail: "constructed capability".to_owned(),
            evidence: vec!["constructed evidence".to_owned()],
            remediation: if status == CapabilityState::Available {
                None
            } else {
                Some("constructed remediation".to_owned())
            },
        },
        supported_guest_arches: vec![host_arch],
        checks: Vec::new(),
    }
}

fn available_report() -> CompatibilityReport {
    let host = HostPlatform::current().expect("test host should be supported");
    report(CapabilityState::Available, host.arch)
}

fn launch() -> VmLaunch {
    let host = HostPlatform::current().expect("test host should be supported");
    VmLaunch {
        guest_arch: host.arch,
        compatibility: available_report(),
    }
}

fn controller(backend: FakeBackend) -> VmController {
    VmController::new(VmId::new("test-vm").expect("valid id"), Box::new(backend))
}

#[tokio::test]
async fn full_lifecycle_reaches_each_confirmed_state() {
    let backend = FakeBackend::new();
    let log = backend.log();
    let controller = controller(backend);

    let snapshot = controller.start(launch()).await.expect("start");
    assert_eq!(snapshot.state, VmState::Running);
    assert_eq!(snapshot.vm_id.as_str(), "test-vm");

    let snapshot = controller.pause().await.expect("pause");
    assert_eq!(snapshot.state, VmState::Paused);

    let snapshot = controller.resume().await.expect("resume");
    assert_eq!(snapshot.state, VmState::Running);

    let snapshot = controller.stop().await.expect("stop");
    assert_eq!(snapshot.state, VmState::Stopped);
    assert_eq!(snapshot.exit_code, Some(0));

    assert_eq!(
        *log.lock().expect("log lock"),
        vec!["start", "pause", "resume", "stop"]
    );

    let json = serde_json::to_value(&snapshot).expect("snapshot serializes");
    assert_eq!(json["state"], "stopped");
    assert_eq!(json["vm_id"], "test-vm");
    assert_eq!(json["exit_code"], 0);
}

#[tokio::test]
async fn invalid_state_requests_return_transition_errors_without_backend_calls() {
    let backend = FakeBackend::new();
    let log = backend.log();
    let controller = controller(backend);

    let error = controller.pause().await.expect_err("cannot pause a new VM");
    assert!(
        matches!(
            error,
            VmError::Core(CoreError::InvalidStateTransition { .. })
        ),
        "error: {error}"
    );
    let error = controller
        .resume()
        .await
        .expect_err("cannot resume a new VM");
    assert!(
        matches!(
            error,
            VmError::Core(CoreError::InvalidStateTransition { .. })
        ),
        "error: {error}"
    );
    let error = controller.stop().await.expect_err("cannot stop a new VM");
    assert!(
        matches!(
            error,
            VmError::Core(CoreError::InvalidStateTransition { .. })
        ),
        "error: {error}"
    );

    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Created);
    assert!(log.lock().expect("log lock").is_empty());
}

#[tokio::test]
async fn unavailable_capability_refuses_launch_and_keeps_state() {
    let backend = FakeBackend::new();
    let log = backend.log();
    let controller = controller(backend);
    let host = HostPlatform::current().expect("test host should be supported");
    let launch = VmLaunch {
        guest_arch: host.arch,
        compatibility: report(CapabilityState::PermissionDenied, host.arch),
    };

    let error = controller
        .start(launch)
        .await
        .expect_err("must refuse launch");
    match error {
        VmError::CapabilityUnavailable {
            status,
            remediation,
            ..
        } => {
            assert_eq!(status, CapabilityState::PermissionDenied);
            assert!(remediation.is_some());
        }
        other => panic!("unexpected error: {other}"),
    }
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Created);
    assert!(log.lock().expect("log lock").is_empty());
}

#[tokio::test]
async fn mismatched_guest_architecture_refuses_launch() {
    let backend = FakeBackend::new();
    let log = backend.log();
    let controller = controller(backend);
    let host = HostPlatform::current().expect("test host should be supported");
    let other_arch = if host.arch == CpuArchitecture::X86_64 {
        CpuArchitecture::Aarch64
    } else {
        CpuArchitecture::X86_64
    };
    let launch = VmLaunch {
        guest_arch: other_arch,
        compatibility: available_report(),
    };

    let error = controller
        .start(launch)
        .await
        .expect_err("must refuse launch");
    assert!(
        matches!(error, VmError::GuestArchitecture(_)),
        "error: {error}"
    );
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Created);
    assert!(log.lock().expect("log lock").is_empty());
}

#[tokio::test]
async fn backend_start_failure_ends_in_failed_and_allows_restart() {
    let mut backend = FakeBackend::new();
    backend.start_result = Err(BackendError::new("start failed", "details"));
    let controller = controller(backend);

    let error = controller
        .start(launch())
        .await
        .expect_err("start must fail");
    assert!(matches!(error, VmError::Backend(_)), "error: {error}");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
    assert_eq!(snapshot.detail.as_deref(), Some("details"));
}

#[tokio::test]
async fn unexpected_backend_exit_moves_running_vm_to_failed() {
    let mut backend = FakeBackend::new();
    backend.status_result = Ok(BackendStatus::Exited {
        exit_code: Some(9),
        detail: "QEMU exited unexpectedly with exit code 9".to_owned(),
    });
    let controller = controller(backend);

    controller.start(launch()).await.expect("start");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
    assert_eq!(snapshot.exit_code, Some(9));
    assert!(
        snapshot
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("exit code 9"))
    );
}

#[tokio::test]
async fn forced_stop_failure_moves_vm_to_failed() {
    let mut backend = FakeBackend::new();
    backend.stop_result = Err(BackendError::new(
        "stop failed",
        "QEMU did not exit; forced termination used",
    ));
    let controller = controller(backend);

    controller.start(launch()).await.expect("start");
    let error = controller.stop().await.expect_err("stop must fail");
    assert!(matches!(error, VmError::Backend(_)), "error: {error}");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
    assert!(
        snapshot
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("forced termination"))
    );
}

#[tokio::test]
async fn backend_status_error_moves_running_vm_to_failed() {
    let mut backend = FakeBackend::new();
    backend.status_result = Err(BackendError::new("probe failed", "QMP connection closed"));
    let controller = controller(backend);

    controller.start(launch()).await.expect("start");
    let snapshot = controller.status().await.expect("status");
    assert_eq!(snapshot.state, VmState::Failed);
    assert_eq!(snapshot.detail.as_deref(), Some("QMP connection closed"));
}
