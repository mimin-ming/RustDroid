//! Virtual machine lifecycle controller and backend interface for RustDroid.
//!
//! This crate owns typed launch data, the backend trait, and the serialized
//! lifecycle controller. It does not depend on QEMU. An application composes
//! [`VmController`] with a backend such as `rustdroid-qemu::QemuBackend`.
//!
//! State changes run in one actor task. Public methods send commands to that
//! task and await its reply, so state queries do not race a transition.

#![forbid(unsafe_code)]

pub mod boot;

use async_trait::async_trait;
use rustdroid_core::{CoreError, CpuArchitecture, VmId, VmState};
use rustdroid_hypervisor::{
    CapabilityState, CompatibilityReport, HypervisorError, require_guest_architecture,
};
use serde::Serialize;

pub use boot::{
    BootDetectionConfig, BootError, BootOutcome, ConsoleLogChannel, GuestChannel, detect_boot,
};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};

/// A short user-facing error message plus developer detail.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct BackendError {
    /// A short message for the user.
    pub message: String,
    /// Developer detail such as OS errors, exit codes, and a bounded output tail.
    pub detail: String,
}

impl BackendError {
    /// Creates a backend error from a short message and developer detail.
    #[must_use]
    pub fn new(message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            detail: detail.into(),
        }
    }
}

/// A request to start one virtual machine.
#[derive(Debug, Clone)]
pub struct VmStartRequest {
    /// The validated VM identifier.
    pub vm_id: VmId,
    /// The guest CPU architecture.
    pub guest_arch: CpuArchitecture,
    /// The M2 host compatibility report for this launch.
    pub compatibility: CompatibilityReport,
}

/// Launch data supplied by the caller to [`VmController::start`].
#[derive(Debug, Clone)]
pub struct VmLaunch {
    /// The guest CPU architecture.
    pub guest_arch: CpuArchitecture,
    /// The M2 host compatibility report for this launch.
    pub compatibility: CompatibilityReport,
}

/// The backend's observed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendStatus {
    /// The backend confirmed that the VM is running.
    Running,
    /// The backend confirmed that the VM is paused.
    Paused,
    /// The backend process has exited.
    Exited {
        /// The process exit code when available.
        exit_code: Option<i32>,
        /// A detail string with exit information and bounded diagnostics.
        detail: String,
    },
}

/// The result of a clean stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopOutcome {
    /// The backend process exit code when available.
    pub exit_code: Option<i32>,
}

/// A VM backend controlled by [`VmController`].
#[async_trait]
pub trait VmBackend: Send {
    /// Starts the VM and returns only after the backend confirms it is running.
    async fn start(&mut self, request: &VmStartRequest) -> Result<(), BackendError>;

    /// Pauses the VM and returns only after the backend confirms it is paused.
    async fn pause(&mut self) -> Result<(), BackendError>;

    /// Resumes the VM and returns only after the backend confirms it is running.
    async fn resume(&mut self) -> Result<(), BackendError>;

    /// Stops the VM and returns only after the backend process exits cleanly.
    async fn stop(&mut self) -> Result<StopOutcome, BackendError>;

    /// Queries the backend state.
    async fn status(&mut self) -> Result<BackendStatus, BackendError>;
}

/// An error from the VM controller.
#[derive(Debug, Error)]
pub enum VmError {
    /// A state transition or value validation failed.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// The M2 compatibility report does not permit a launch.
    #[error("virtualization backend is not available ({status}): {detail}")]
    CapabilityUnavailable {
        /// The capability state from the M2 report.
        status: CapabilityState,
        /// The M2 detail text.
        detail: String,
        /// The M2 remediation text.
        remediation: Option<String>,
    },

    /// The guest architecture cannot run natively on the host.
    #[error(transparent)]
    GuestArchitecture(#[from] HypervisorError),

    /// The backend failed.
    #[error("VM backend failed: {0}")]
    Backend(#[from] BackendError),

    /// The controller actor is no longer running.
    #[error("VM controller is no longer running")]
    ControllerClosed,
}

/// A serializable view of the VM state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VmSnapshot {
    /// The VM identifier.
    pub vm_id: VmId,
    /// The current lifecycle state.
    pub state: VmState,
    /// A short detail about the last state change.
    pub detail: Option<String>,
    /// The backend process exit code when the VM failed or stopped.
    pub exit_code: Option<i32>,
}

enum Command {
    Start {
        launch: Box<VmLaunch>,
        reply: oneshot::Sender<Result<VmSnapshot, VmError>>,
    },
    Pause {
        reply: oneshot::Sender<Result<VmSnapshot, VmError>>,
    },
    Resume {
        reply: oneshot::Sender<Result<VmSnapshot, VmError>>,
    },
    Stop {
        reply: oneshot::Sender<Result<VmSnapshot, VmError>>,
    },
    Status {
        reply: oneshot::Sender<Result<VmSnapshot, VmError>>,
    },
}

/// A serialized lifecycle controller for one virtual machine.
pub struct VmController {
    commands: mpsc::Sender<Command>,
}

impl VmController {
    /// Creates a controller and starts its actor task.
    ///
    /// Call this inside a Tokio runtime. The actor owns the backend for the
    /// lifetime of the controller.
    #[must_use]
    pub fn new(vm_id: VmId, backend: Box<dyn VmBackend>) -> Self {
        let (commands, receiver) = mpsc::channel(16);
        tokio::spawn(run_actor(vm_id, backend, receiver));
        Self { commands }
    }

    /// Starts the VM.
    ///
    /// The M2 capability report and guest architecture are checked before the
    /// backend is called. The state moves to `Failed` when the backend fails.
    ///
    /// # Errors
    ///
    /// Returns [`VmError`] when the transition is not allowed, the capability
    /// report is not available, the guest architecture is unsupported, or the
    /// backend fails to start.
    pub async fn start(&self, launch: VmLaunch) -> Result<VmSnapshot, VmError> {
        self.send(|reply| Command::Start {
            launch: Box::new(launch),
            reply,
        })
        .await
    }

    /// Pauses a running VM.
    ///
    /// # Errors
    ///
    /// Returns [`VmError`] when the state does not allow a pause or the
    /// backend fails.
    pub async fn pause(&self) -> Result<VmSnapshot, VmError> {
        self.send(|reply| Command::Pause { reply }).await
    }

    /// Resumes a paused VM.
    ///
    /// # Errors
    ///
    /// Returns [`VmError`] when the state does not allow a resume or the
    /// backend fails.
    pub async fn resume(&self) -> Result<VmSnapshot, VmError> {
        self.send(|reply| Command::Resume { reply }).await
    }

    /// Stops the VM and waits for backend exit.
    ///
    /// # Errors
    ///
    /// Returns [`VmError`] when the state does not allow a stop or the backend
    /// fails to stop cleanly.
    pub async fn stop(&self) -> Result<VmSnapshot, VmError> {
        self.send(|reply| Command::Stop { reply }).await
    }

    /// Returns the current state and checks the backend for an unexpected exit.
    ///
    /// # Errors
    ///
    /// Returns [`VmError::ControllerClosed`] when the actor task is gone.
    pub async fn status(&self) -> Result<VmSnapshot, VmError> {
        self.send(|reply| Command::Status { reply }).await
    }

    async fn send(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<VmSnapshot, VmError>>) -> Command,
    ) -> Result<VmSnapshot, VmError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(make(reply))
            .await
            .map_err(|_| VmError::ControllerClosed)?;
        response.await.map_err(|_| VmError::ControllerClosed)?
    }
}

struct Actor {
    vm_id: VmId,
    backend: Box<dyn VmBackend>,
    state: VmState,
    detail: Option<String>,
    exit_code: Option<i32>,
}

async fn run_actor(
    vm_id: VmId,
    backend: Box<dyn VmBackend>,
    mut receiver: mpsc::Receiver<Command>,
) {
    let mut actor = Actor {
        vm_id,
        backend,
        state: VmState::Created,
        detail: None,
        exit_code: None,
    };
    while let Some(command) = receiver.recv().await {
        match command {
            Command::Start { launch, reply } => {
                let _ = reply.send(actor.start(*launch).await);
            }
            Command::Pause { reply } => {
                let _ = reply.send(actor.pause().await);
            }
            Command::Resume { reply } => {
                let _ = reply.send(actor.resume().await);
            }
            Command::Stop { reply } => {
                let _ = reply.send(actor.stop().await);
            }
            Command::Status { reply } => {
                let _ = reply.send(Ok(actor.status().await));
            }
        }
    }
}

impl Actor {
    fn snapshot(&self) -> VmSnapshot {
        VmSnapshot {
            vm_id: self.vm_id.clone(),
            state: self.state,
            detail: self.detail.clone(),
            exit_code: self.exit_code,
        }
    }

    fn force_failed(&mut self, detail: String, exit_code: Option<i32>) {
        if let Ok(next) = self.state.transition(VmState::Failed) {
            self.state = next;
        }
        self.detail = Some(detail);
        self.exit_code = exit_code;
    }

    async fn start(&mut self, launch: VmLaunch) -> Result<VmSnapshot, VmError> {
        let starting = self.state.transition(VmState::Starting)?;
        if !launch.compatibility.is_available() {
            let capability = &launch.compatibility.capability;
            return Err(VmError::CapabilityUnavailable {
                status: capability.status,
                detail: capability.detail.clone(),
                remediation: capability.remediation.clone(),
            });
        }
        require_guest_architecture(launch.compatibility.host.arch, launch.guest_arch)?;
        self.state = starting;
        self.detail = None;
        self.exit_code = None;

        let request = VmStartRequest {
            vm_id: self.vm_id.clone(),
            guest_arch: launch.guest_arch,
            compatibility: launch.compatibility,
        };
        match self.backend.start(&request).await {
            Ok(()) => {
                self.state = self.state.transition(VmState::Running)?;
                self.detail = Some("backend confirmed running".to_owned());
                Ok(self.snapshot())
            }
            Err(error) => {
                self.force_failed(error.detail.clone(), None);
                Err(VmError::Backend(error))
            }
        }
    }

    async fn pause(&mut self) -> Result<VmSnapshot, VmError> {
        let paused = self.state.transition(VmState::Paused)?;
        match self.backend.pause().await {
            Ok(()) => {
                self.state = paused;
                self.detail = Some("backend confirmed paused".to_owned());
                Ok(self.snapshot())
            }
            Err(error) => {
                self.force_failed(error.detail.clone(), None);
                Err(VmError::Backend(error))
            }
        }
    }

    async fn resume(&mut self) -> Result<VmSnapshot, VmError> {
        let running = self.state.transition(VmState::Running)?;
        match self.backend.resume().await {
            Ok(()) => {
                self.state = running;
                self.detail = Some("backend confirmed running".to_owned());
                Ok(self.snapshot())
            }
            Err(error) => {
                self.force_failed(error.detail.clone(), None);
                Err(VmError::Backend(error))
            }
        }
    }

    async fn stop(&mut self) -> Result<VmSnapshot, VmError> {
        let stopping = self.state.transition(VmState::Stopping)?;
        self.state = stopping;
        match self.backend.stop().await {
            Ok(outcome) => {
                self.state = self.state.transition(VmState::Stopped)?;
                self.exit_code = outcome.exit_code;
                self.detail = Some(match outcome.exit_code {
                    Some(code) => format!("backend exited with code {code}"),
                    None => "backend exited".to_owned(),
                });
                Ok(self.snapshot())
            }
            Err(error) => {
                self.force_failed(error.detail.clone(), None);
                Err(VmError::Backend(error))
            }
        }
    }

    async fn status(&mut self) -> VmSnapshot {
        if self.state.has_active_backend() {
            match self.backend.status().await {
                Ok(BackendStatus::Running | BackendStatus::Paused) => {}
                Ok(BackendStatus::Exited { exit_code, detail }) => {
                    self.force_failed(detail, exit_code);
                }
                Err(error) => {
                    self.force_failed(error.detail, None);
                }
            }
        }
        self.snapshot()
    }
}
