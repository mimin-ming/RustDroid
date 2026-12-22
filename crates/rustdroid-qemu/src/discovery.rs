//! QEMU binary discovery and version verification.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use rustdroid_core::CpuArchitecture;
use tokio::io::AsyncReadExt;

use crate::{
    args::qemu_binary_name,
    error::QemuError,
    version::{QemuVersion, check_supported, parse_version_line},
};

/// The largest `--version` output RustDroid reads, in bytes.
const MAX_VERSION_OUTPUT_BYTES: usize = 64 * 1024;

/// Timeout values for QEMU discovery, QMP control, and shutdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QemuTimeouts {
    /// Timeout for the `--version` probe.
    pub version: Duration,
    /// Timeout for connecting to the QMP endpoint.
    pub connect: Duration,
    /// Timeout for QMP greeting, handshake, and commands.
    pub command: Duration,
    /// Timeout for QEMU to exit after a stop request.
    pub shutdown: Duration,
}

impl Default for QemuTimeouts {
    fn default() -> Self {
        Self {
            version: Duration::from_secs(5),
            connect: Duration::from_secs(5),
            command: Duration::from_secs(5),
            shutdown: Duration::from_secs(5),
        }
    }
}

/// A verified QEMU binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QemuInstallation {
    /// The resolved executable path.
    pub path: PathBuf,
    /// The parsed QEMU version.
    pub version: QemuVersion,
    /// The raw first line reported by `--version`.
    pub version_line: String,
    /// The executable size in bytes when available.
    pub file_size: Option<u64>,
}

/// Discovers a QEMU binary and verifies its version.
///
/// When `explicit_path` is set, only that path is used. Otherwise the
/// architecture-specific binary is searched in the directories from `PATH`.
///
/// # Errors
///
/// Returns a [`QemuError`] when no binary is found, the path is not usable,
/// the version probe fails, or the version is unsupported.
pub async fn discover_qemu(
    guest_arch: CpuArchitecture,
    explicit_path: Option<&Path>,
    timeouts: &QemuTimeouts,
) -> Result<QemuInstallation, QemuError> {
    let search_dirs = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    discover_qemu_in(guest_arch, explicit_path, &search_dirs, timeouts).await
}

/// Discovers a QEMU binary using an explicit list of search directories.
///
/// This is the testable form of [`discover_qemu`].
///
/// # Errors
///
/// Returns a [`QemuError`] when no binary is found, the path is not usable,
/// the version probe fails, or the version is unsupported.
pub async fn discover_qemu_in(
    guest_arch: CpuArchitecture,
    explicit_path: Option<&Path>,
    search_dirs: &[PathBuf],
    timeouts: &QemuTimeouts,
) -> Result<QemuInstallation, QemuError> {
    let binary_name = qemu_binary_name(guest_arch);
    let path = if let Some(explicit) = explicit_path {
        validate_executable(explicit)?;
        explicit.to_path_buf()
    } else {
        let mut checked = Vec::new();
        let mut found = None;
        for directory in search_dirs {
            let candidate = directory.join(&binary_name);
            checked.push(candidate.display().to_string());
            if candidate.is_file() && is_executable(&candidate) {
                found = Some(candidate);
                break;
            }
        }
        found.ok_or_else(|| QemuError::NotFound {
            arch: guest_arch,
            checked: checked.join(", "),
        })?
    };
    probe_version(&path, timeouts.version).await
}

fn validate_executable(path: &Path) -> Result<(), QemuError> {
    if !path.is_file() {
        return Err(QemuError::NotAFile {
            path: path.to_path_buf(),
        });
    }
    if !is_executable(path) {
        return Err(QemuError::NotExecutable {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

fn format_exit_status(status: &std::process::ExitStatus) -> String {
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

async fn probe_version(path: &Path, timeout: Duration) -> Result<QemuInstallation, QemuError> {
    let mut child = tokio::process::Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|source| QemuError::VersionSpawn {
            path: path.to_path_buf(),
            source,
        })?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let output = tokio::time::timeout(timeout, async {
        let read_stdout = async {
            let mut bytes = Vec::new();
            if let Some(stdout) = stdout.as_mut() {
                let _ = stdout
                    .take(u64::try_from(MAX_VERSION_OUTPUT_BYTES).unwrap_or(u64::MAX))
                    .read_to_end(&mut bytes)
                    .await;
            }
            bytes
        };
        let read_stderr = async {
            let mut bytes = Vec::new();
            if let Some(stderr) = stderr.as_mut() {
                let _ = stderr
                    .take(u64::try_from(MAX_VERSION_OUTPUT_BYTES).unwrap_or(u64::MAX))
                    .read_to_end(&mut bytes)
                    .await;
            }
            bytes
        };
        let (stdout, stderr, status) = tokio::join!(read_stdout, read_stderr, child.wait());
        (stdout, stderr, status)
    })
    .await
    .map_err(|_| QemuError::VersionTimeout {
        path: path.to_path_buf(),
        timeout,
    })?;

    let (stdout, stderr, status) = output;
    let status = status.map_err(|source| QemuError::VersionSpawn {
        path: path.to_path_buf(),
        source,
    })?;
    if !status.success() {
        return Err(QemuError::VersionFailed {
            path: path.to_path_buf(),
            status: format_exit_status(&status),
        });
    }
    let first_line = String::from_utf8_lossy(&stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    let line_for_error = if first_line.is_empty() {
        String::from_utf8_lossy(&stderr)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned()
    } else {
        first_line.clone()
    };
    let version = parse_version_line(&line_for_error)?;
    check_supported(version)?;
    let file_size = std::fs::metadata(path).map(|metadata| metadata.len()).ok();
    Ok(QemuInstallation {
        path: path.to_path_buf(),
        version,
        version_line: first_line,
        file_size,
    })
}
