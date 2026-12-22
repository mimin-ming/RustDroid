//! QEMU backend implementing the `rustdroid-vm` backend interface.

use std::{
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use rustdroid_core::VirtualizationBackend;
use rustdroid_hypervisor::require_guest_architecture;
use rustdroid_platform::ProcessTree;
use rustdroid_vm::{BackendError, BackendStatus, StopOutcome, VmBackend, VmStartRequest};
use serde_json::Value;
use tempfile::TempDir;
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStderr, Command},
    task::JoinHandle,
    time::timeout,
};

use crate::{
    args::build_qemu_args,
    discovery::{QemuInstallation, QemuTimeouts, discover_qemu},
    error::QemuError,
    qmp::{QmpClient, QmpError},
    transport::{QmpEndpoint, QmpStream},
};

/// The largest QEMU stderr tail kept in memory, in bytes.
const MAX_STDERR_TAIL_BYTES: usize = 8 * 1024;

/// Configuration for [`QemuBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QemuBackendConfig {
    /// An explicit QEMU executable path. When `None`, `PATH` is searched.
    pub qemu_path: Option<PathBuf>,
    /// An optional QEMU machine type, such as `q35` or `virt`.
    pub machine: Option<String>,
    /// An optional QEMU CPU model (`-cpu`).
    pub cpu: Option<String>,
    /// Guest memory in MiB. Must be greater than zero.
    pub memory_mb: u32,
    /// Number of virtual CPUs.
    pub vcpu_count: u8,
    /// Kernel image path, when booting with `-kernel`.
    pub kernel: Option<PathBuf>,
    /// Initial ramdisk path, when booting with `-initrd`.
    pub ramdisk: Option<PathBuf>,
    /// Kernel command line (`-append`), when booting with `-kernel`.
    pub kernel_cmdline: Option<String>,
    /// File that receives the serial console (`-serial file:`).
    pub serial_log: Option<PathBuf>,
    /// Drives to attach.
    pub drives: Vec<crate::args::DriveSpec>,
    /// Host-side display transport.
    pub display: crate::DisplayMode,
    /// Timeouts for discovery, QMP, and shutdown.
    pub timeouts: QemuTimeouts,
}

impl Default for QemuBackendConfig {
    fn default() -> Self {
        Self {
            qemu_path: None,
            machine: None,
            cpu: None,
            memory_mb: 128,
            vcpu_count: 4,
            kernel: None,
            ramdisk: None,
            kernel_cmdline: None,
            serial_log: None,
            drives: Vec::new(),
            display: crate::DisplayMode::None,
            timeouts: QemuTimeouts::default(),
        }
    }
}

struct ExitInfo {
    exit_code: Option<i32>,
    detail: String,
}

/// A QEMU process backend for one virtual machine.
pub struct QemuBackend {
    config: QemuBackendConfig,
    installation: Option<QemuInstallation>,
    runtime: Option<TempDir>,
    endpoint: Option<QmpEndpoint>,
    child: Option<Child>,
    process_tree: Option<ProcessTree>,
    qmp: Option<QmpClient<QmpStream>>,
    stderr_tail: Option<Arc<Mutex<String>>>,
    stderr_task: Option<JoinHandle<()>>,
    exit_info: Option<ExitInfo>,
    accelerator_proof: Option<String>,
}

impl QemuBackend {
    /// Creates a backend with the given configuration.
    #[must_use]
    pub fn new(config: QemuBackendConfig) -> Self {
        Self {
            config,
            installation: None,
            runtime: None,
            endpoint: None,
            child: None,
            process_tree: None,
            qmp: None,
            stderr_tail: None,
            stderr_task: None,
            exit_info: None,
            accelerator_proof: None,
        }
    }

    /// Returns the verified QEMU installation from the current or last run.
    #[must_use]
    pub fn installation(&self) -> Option<&QemuInstallation> {
        self.installation.as_ref()
    }

    /// Returns the private runtime directory while a VM is running.
    #[must_use]
    pub fn runtime_directory(&self) -> Option<&Path> {
        self.runtime.as_ref().map(TempDir::path)
    }

    /// Returns the accelerator evidence reported by QMP for the current run.
    #[must_use]
    pub fn accelerator_proof(&self) -> Option<&str> {
        self.accelerator_proof.as_deref()
    }

    /// Returns the current QEMU standard-error tail, when captured.
    #[must_use]
    pub fn stderr_tail(&self) -> Option<String> {
        self.stderr_tail.as_ref().map(stderr_snapshot)
    }

    fn diagnostics(&self) -> String {
        let stderr = self
            .stderr_tail
            .as_ref()
            .map(stderr_snapshot)
            .unwrap_or_default();
        let events = self
            .qmp
            .as_ref()
            .map(QmpClient::event_names)
            .unwrap_or_else(|| "none".to_owned());
        format!("stderr tail: {stderr:?}; qmp events: {events}")
    }

    fn with_diagnostics(&self, error: QemuError) -> BackendError {
        let message = error.user_message().to_owned();
        let detail = format!("{error}; {}", self.diagnostics());
        BackendError::new(message, detail)
    }

    fn build_exit_detail(&self, status: &ExitStatus) -> String {
        format!(
            "QEMU exited unexpectedly with {}; {}",
            format_exit_status(status),
            self.diagnostics()
        )
    }

    fn cleanup_resources(&mut self) {
        self.qmp = None;
        self.endpoint = None;
        self.runtime = None;
        if let Some(task) = self.stderr_task.take() {
            task.abort();
        }
        if let Some(mut tree) = self.process_tree.take() {
            tree.disarm();
        }
        self.stderr_tail = None;
    }

    fn terminate_process_tree(&mut self) {
        if let Some(tree) = self.process_tree.as_ref() {
            let _ = tree.terminate_all();
        }
    }

    async fn start_inner(&mut self, request: &VmStartRequest) -> Result<(), BackendError> {
        if self.child.is_some() {
            return Err(QemuError::InvalidConfig {
                message: "the QEMU backend is already running".to_owned(),
            }
            .into_backend_error());
        }
        if !request.compatibility.is_available() {
            return Err(QemuError::InvalidConfig {
                message: "the M2 virtualization capability is not available".to_owned(),
            }
            .into_backend_error());
        }
        if let Err(error) =
            require_guest_architecture(request.compatibility.host.arch, request.guest_arch)
        {
            return Err(QemuError::InvalidConfig {
                message: error.to_string(),
            }
            .into_backend_error());
        }

        if self.config.memory_mb == 0 {
            return Err(QemuError::InvalidConfig {
                message: "memory_mb must be greater than zero".to_owned(),
            }
            .into_backend_error());
        }
        if self.config.vcpu_count == 0 {
            return Err(QemuError::InvalidConfig {
                message: "vcpu_count must be greater than zero".to_owned(),
            }
            .into_backend_error());
        }
        if let Some(kernel) = &self.config.kernel {
            if !kernel.is_file() {
                return Err(QemuError::InvalidConfig {
                    message: format!("kernel image not found: {}", kernel.display()),
                }
                .into_backend_error());
            }
        }
        if let Some(ramdisk) = &self.config.ramdisk {
            if !ramdisk.is_file() {
                return Err(QemuError::InvalidConfig {
                    message: format!("ramdisk image not found: {}", ramdisk.display()),
                }
                .into_backend_error());
            }
        }
        for drive in &self.config.drives {
            if !drive.path.is_file() {
                return Err(QemuError::InvalidConfig {
                    message: format!("drive image not found: {}", drive.path.display()),
                }
                .into_backend_error());
            }
        }
        // VNC always binds to the loopback address (127.0.0.1) by construction,
        // because DisplayMode::Vnc carries no host field and build_qemu_args
        // hardcodes 127.0.0.1.

        let accelerator = request.compatibility.backend;
        let installation = discover_qemu(
            request.guest_arch,
            self.config.qemu_path.as_deref(),
            &self.config.timeouts,
        )
        .await
        .map_err(QemuError::into_backend_error)?;

        let runtime = tempfile::Builder::new()
            .prefix(&format!("rustdroid-{}-", request.vm_id))
            .tempdir()
            .map_err(|error| {
                QemuError::RuntimeDir {
                    detail: error.to_string(),
                }
                .into_backend_error()
            })?;
        let endpoint =
            QmpEndpoint::allocate(runtime.path()).map_err(QemuError::into_backend_error)?;
        let spec = crate::args::QemuLaunchSpec {
            machine: self.config.machine.as_deref(),
            cpu: self.config.cpu.as_deref(),
            memory_mb: self.config.memory_mb,
            vcpu_count: self.config.vcpu_count,
            kernel: self.config.kernel.as_deref(),
            ramdisk: self.config.ramdisk.as_deref(),
            append: self.config.kernel_cmdline.as_deref(),
            serial_log: self.config.serial_log.as_deref(),
            drives: &self.config.drives,
            display: self.config.display,
        };
        let args = build_qemu_args(
            &request.vm_id,
            accelerator,
            &spec,
            &endpoint.qemu_argument(),
        )
        .map_err(QemuError::into_backend_error)?;

        tracing::info!(
            "QEMU command line: {} {}",
            installation.path.display(),
            args.join(" ")
        );

        let mut command = Command::new(&installation.path);
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        {
            command.process_group(0);
        }
        let mut child = command
            .spawn()
            .map_err(|source| QemuError::Spawn { source }.into_backend_error())?;
        let Some(pid) = child.id() else {
            let status = force_kill(&mut child).await;
            let detail = match status {
                Some(status) => format!("QEMU was terminated with {}", format_exit_status(&status)),
                None => "QEMU was terminated".to_owned(),
            };
            return Err(BackendError::new(
                "QEMU did not expose a process identifier",
                detail,
            ));
        };
        let process_tree = match ProcessTree::attach(pid) {
            Ok(tree) => tree,
            Err(error) => {
                let status = force_kill(&mut child).await;
                let detail = match status {
                    Some(status) => {
                        format!("QEMU was terminated with {}", format_exit_status(&status))
                    }
                    None => "QEMU was terminated".to_owned(),
                };
                return Err(BackendError::new(
                    "Could not isolate the QEMU process tree",
                    format!("{error}; after failure: {detail}"),
                ));
            }
        };
        let Some(stderr) = child.stderr.take() else {
            let _ = process_tree.terminate_all();
            let status = force_kill(&mut child).await;
            let detail = match status {
                Some(status) => format!("QEMU was terminated with {}", format_exit_status(&status)),
                None => "QEMU was terminated".to_owned(),
            };
            return Err(BackendError::new(
                "Could not capture QEMU standard error",
                detail,
            ));
        };
        let tail = Arc::new(Mutex::new(String::new()));
        let stderr_task = spawn_stderr_reader(stderr, Arc::clone(&tail));

        let init_result: Result<(QmpClient<QmpStream>, String), QemuError> = async {
            let stream = endpoint.connect(self.config.timeouts.connect).await?;
            let mut qmp = QmpClient::new(stream);
            qmp.read_greeting(self.config.timeouts.command).await?;
            qmp.handshake(self.config.timeouts.command).await?;
            let proof =
                verify_accelerator(&mut qmp, accelerator, self.config.timeouts.command).await?;
            qmp.execute("cont", None, self.config.timeouts.command)
                .await?;
            let status = query_status(&mut qmp, self.config.timeouts.command).await?;
            if status != "running" {
                return Err(QemuError::UnexpectedStatus { status });
            }
            Ok((qmp, proof))
        }
        .await;

        match init_result {
            Ok((qmp, proof)) => {
                self.installation = Some(installation);
                self.runtime = Some(runtime);
                self.endpoint = Some(endpoint);
                self.child = Some(child);
                self.qmp = Some(qmp);
                self.stderr_tail = Some(tail);
                self.stderr_task = Some(stderr_task);
                self.exit_info = None;
                self.accelerator_proof = Some(proof);
                self.process_tree = Some(process_tree);
                Ok(())
            }
            Err(error) => {
                stderr_task.abort();
                let _ = process_tree.terminate_all();
                let status = force_kill(&mut child).await;
                let status_text = status
                    .as_ref()
                    .map(format_exit_status)
                    .unwrap_or_else(|| "process not running".to_owned());
                let stderr_text = stderr_snapshot(&tail);
                drop(runtime);
                let message = error.user_message().to_owned();
                let detail =
                    format!("{error}; after failure: {status_text}; stderr tail: {stderr_text:?}");
                Err(BackendError::new(message, detail))
            }
        }
    }

    async fn pause_inner(&mut self) -> Result<(), BackendError> {
        let result = {
            if let Some(qmp) = self.qmp.as_mut() {
                async {
                    qmp.execute("stop", None, self.config.timeouts.command)
                        .await?;
                    let status = query_status(qmp, self.config.timeouts.command).await?;
                    if status != "paused" {
                        return Err(QemuError::UnexpectedStatus { status });
                    }
                    Ok(())
                }
                .await
            } else {
                Err(QemuError::NotRunning)
            }
        };
        result.map_err(|error| self.with_diagnostics(error))
    }

    async fn resume_inner(&mut self) -> Result<(), BackendError> {
        let result = {
            if let Some(qmp) = self.qmp.as_mut() {
                async {
                    qmp.execute("cont", None, self.config.timeouts.command)
                        .await?;
                    let status = query_status(qmp, self.config.timeouts.command).await?;
                    if status != "running" {
                        return Err(QemuError::UnexpectedStatus { status });
                    }
                    Ok(())
                }
                .await
            } else {
                Err(QemuError::NotRunning)
            }
        };
        result.map_err(|error| self.with_diagnostics(error))
    }

    async fn stop_inner(&mut self) -> Result<StopOutcome, BackendError> {
        let Some(mut child) = self.child.take() else {
            return Err(QemuError::NotRunning.into_backend_error());
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                let detail = self.build_exit_detail(&status);
                self.cleanup_resources();
                let exit_code = status.code();
                self.exit_info = Some(ExitInfo {
                    exit_code,
                    detail: detail.clone(),
                });
                return Err(BackendError::new(
                    "QEMU had already exited unexpectedly",
                    detail,
                ));
            }
            Ok(None) => {}
            Err(error) => {
                self.child = Some(child);
                return Err(BackendError::new(
                    "Could not query the QEMU process",
                    format!("failed to inspect QEMU process state: {error}"),
                ));
            }
        }

        let mut quit_note = "quit was sent".to_owned();
        if let Some(qmp) = self.qmp.as_mut() {
            if let Err(error) = qmp.send_quit(self.config.timeouts.command).await {
                quit_note = format!("quit write failed: {error}");
            }
        }

        match timeout(self.config.timeouts.shutdown, child.wait()).await {
            Ok(Ok(status)) => {
                let exit_code = status.code();
                let detail = format!("QEMU exited with {}", format_exit_status(&status));
                self.cleanup_resources();
                self.exit_info = Some(ExitInfo { exit_code, detail });
                Ok(StopOutcome { exit_code })
            }
            Ok(Err(error)) => {
                self.cleanup_resources();
                Err(BackendError::new(
                    "QEMU stop failed",
                    format!("failed to wait for QEMU exit: {error}"),
                ))
            }
            Err(_) => {
                let stderr = self
                    .stderr_tail
                    .as_ref()
                    .map(stderr_snapshot)
                    .unwrap_or_default();
                let events = self
                    .qmp
                    .as_ref()
                    .map(QmpClient::event_names)
                    .unwrap_or_else(|| "none".to_owned());
                self.terminate_process_tree();
                let _ = child.start_kill();
                let _ = timeout(Duration::from_secs(2), child.wait()).await;
                self.cleanup_resources();
                let detail = format!(
                    "QEMU did not exit within {:?} after stop; forced termination used; {quit_note}; stderr tail: {stderr:?}; qmp events: {events}",
                    self.config.timeouts.shutdown
                );
                self.exit_info = Some(ExitInfo {
                    exit_code: None,
                    detail: detail.clone(),
                });
                Err(BackendError::new("QEMU did not stop cleanly", detail))
            }
        }
    }

    async fn status_inner(&mut self) -> Result<BackendStatus, BackendError> {
        if let Some(exit) = &self.exit_info {
            return Ok(BackendStatus::Exited {
                exit_code: exit.exit_code,
                detail: exit.detail.clone(),
            });
        }
        let Some(mut child) = self.child.take() else {
            return Err(QemuError::NotRunning.into_backend_error());
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                let detail = self.build_exit_detail(&status);
                let exit_code = status.code();
                self.cleanup_resources();
                self.exit_info = Some(ExitInfo {
                    exit_code,
                    detail: detail.clone(),
                });
                return Ok(BackendStatus::Exited { exit_code, detail });
            }
            Ok(None) => {}
            Err(error) => {
                self.child = Some(child);
                return Err(BackendError::new(
                    "Could not query the QEMU process",
                    format!("failed to inspect QEMU process state: {error}"),
                ));
            }
        }

        let status_result = {
            if let Some(qmp) = self.qmp.as_mut() {
                query_status(qmp, self.config.timeouts.command).await
            } else {
                Err(QemuError::NotRunning)
            }
        };

        match status_result {
            Ok(status) if status == "running" => {
                self.child = Some(child);
                Ok(BackendStatus::Running)
            }
            Ok(status) if status == "paused" => {
                self.child = Some(child);
                Ok(BackendStatus::Paused)
            }
            Ok(status) => {
                let detail = self
                    .build_failure_detail(&format!("QMP reported unexpected status {status:?}"));
                self.terminate_process_tree();
                let _ = force_kill(&mut child).await;
                self.cleanup_resources();
                self.exit_info = Some(ExitInfo {
                    exit_code: None,
                    detail: detail.clone(),
                });
                Err(BackendError::new("The QEMU process failed", detail))
            }
            Err(error) => {
                // QMP can fail because the process has just exited. Give the
                // process a short time to be reaped so the exit code and
                // stderr tail are reported instead of the QMP transport error.
                let exit_detail = match timeout(Duration::from_secs(1), child.wait()).await {
                    Ok(Ok(status)) => Some((status.code(), self.build_exit_detail(&status))),
                    _ => None,
                };
                let (exit_code, detail) = match exit_detail {
                    Some((exit_code, detail)) => (exit_code, detail),
                    None => {
                        let detail =
                            self.build_failure_detail(&format!("QMP status query failed: {error}"));
                        self.terminate_process_tree();
                        let exit_status = force_kill(&mut child).await;
                        (exit_status.and_then(|status| status.code()), detail)
                    }
                };
                self.cleanup_resources();
                self.exit_info = Some(ExitInfo {
                    exit_code,
                    detail: detail.clone(),
                });
                Ok(BackendStatus::Exited { exit_code, detail })
            }
        }
    }

    fn build_failure_detail(&self, context: &str) -> String {
        format!("{context}; {}", self.diagnostics())
    }
}

#[async_trait]
impl VmBackend for QemuBackend {
    async fn start(&mut self, request: &VmStartRequest) -> Result<(), BackendError> {
        self.start_inner(request).await
    }

    async fn pause(&mut self) -> Result<(), BackendError> {
        self.pause_inner().await
    }

    async fn resume(&mut self) -> Result<(), BackendError> {
        self.resume_inner().await
    }

    async fn stop(&mut self) -> Result<StopOutcome, BackendError> {
        self.stop_inner().await
    }

    async fn status(&mut self) -> Result<BackendStatus, BackendError> {
        self.status_inner().await
    }
}

async fn query_status(
    qmp: &mut QmpClient<QmpStream>,
    timeout_duration: Duration,
) -> Result<String, QemuError> {
    let value = qmp.execute("query-status", None, timeout_duration).await?;
    let status =
        value
            .get("status")
            .and_then(Value::as_str)
            .ok_or_else(|| QemuError::UnexpectedStatus {
                status: "missing status field".to_owned(),
            })?;
    Ok(status.to_owned())
}

async fn verify_accelerator(
    qmp: &mut QmpClient<QmpStream>,
    expected: VirtualizationBackend,
    timeout_duration: Duration,
) -> Result<String, QemuError> {
    let expected_name = expected.qemu_accelerator_name();
    match qmp
        .execute("query-accelerators", None, timeout_duration)
        .await
    {
        Ok(value) => {
            let enabled = value.get("enabled").and_then(Value::as_str).unwrap_or("");
            let present = value
                .get("present")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        item.as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(expected_name))
                    })
                });
            if enabled.eq_ignore_ascii_case(expected_name) && present {
                Ok(format!("query-accelerators reported enabled = {enabled}"))
            } else {
                Err(QemuError::AccelerationNotProven {
                    detail: format!(
                        "query-accelerators reported enabled = {enabled:?}, present contains {expected_name} = {present}; expected enabled = {expected_name:?}"
                    ),
                })
            }
        }
        Err(QmpError::Command { class, description })
            if is_unknown_command(&class, &description) =>
        {
            match qmp
                .execute("query-accelerator", None, timeout_duration)
                .await
            {
                Ok(value) => {
                    let name = value.get("name").and_then(Value::as_str).unwrap_or("");
                    if name.eq_ignore_ascii_case(expected_name) {
                        Ok(format!("query-accelerator reported name = {name}"))
                    } else {
                        Err(QemuError::AccelerationNotProven {
                            detail: format!(
                                "query-accelerator reported name = {name:?}; expected {expected_name:?}"
                            ),
                        })
                    }
                }
                Err(QmpError::Command { class, description })
                    if is_unknown_command(&class, &description) =>
                {
                    verify_accelerator_legacy(qmp, expected, timeout_duration).await
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(error) => Err(error.into()),
    }
}

async fn verify_accelerator_legacy(
    qmp: &mut QmpClient<QmpStream>,
    expected: VirtualizationBackend,
    timeout_duration: Duration,
) -> Result<String, QemuError> {
    let expected_name = expected.qemu_accelerator_name();
    if expected != VirtualizationBackend::Kvm {
        return Err(QemuError::AccelerationNotProven {
            detail: format!(
                "this QEMU build exposes neither query-accelerators nor query-accelerator; cannot prove {expected_name} is active"
            ),
        });
    }
    let value = qmp.execute("query-kvm", None, timeout_duration).await?;
    let enabled = value
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let present = value
        .get("present")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if enabled && present {
        Ok("query-kvm reported enabled = true, present = true".to_owned())
    } else {
        Err(QemuError::AccelerationNotProven {
            detail: format!("query-kvm reported enabled = {enabled}, present = {present}"),
        })
    }
}

fn is_unknown_command(class: &str, description: &str) -> bool {
    class.eq_ignore_ascii_case("CommandNotFound")
        || description.to_ascii_lowercase().contains("not been found")
}

fn spawn_stderr_reader(mut stderr: ChildStderr, tail: Arc<Mutex<String>>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut buffer = [0u8; 4096];
        loop {
            match stderr.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    let text = String::from_utf8_lossy(&buffer[..read]);
                    tracing::debug!("QEMU stderr: {}", text.trim_end());
                    let Ok(mut guard) = tail.lock() else {
                        break;
                    };
                    guard.push_str(&text);
                    if guard.len() > MAX_STDERR_TAIL_BYTES {
                        let mut cut = guard.len() - MAX_STDERR_TAIL_BYTES;
                        while cut < guard.len() && !guard.is_char_boundary(cut) {
                            cut += 1;
                        }
                        let trimmed = guard[cut..].to_owned();
                        *guard = trimmed;
                    }
                }
            }
        }
    })
}

fn stderr_snapshot(tail: &Arc<Mutex<String>>) -> String {
    tail.lock()
        .map(|guard| guard.trim().to_owned())
        .unwrap_or_default()
}

async fn force_kill(child: &mut Child) -> Option<ExitStatus> {
    if let Ok(Some(status)) = child.try_wait() {
        return Some(status);
    }
    let _ = child.start_kill();
    match timeout(Duration::from_secs(2), child.wait()).await {
        Ok(Ok(status)) => Some(status),
        _ => None,
    }
}

fn format_exit_status(status: &ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                if let Some(signal) = status.signal() {
                    return format!("signal {signal}");
                }
            }
            "unknown exit status".to_owned()
        }
    }
}
