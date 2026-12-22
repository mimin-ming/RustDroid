//! Boot completion detection for a running guest.
//!
//! This module is layout-independent: it talks to the guest only through the
//! [`GuestChannel`] trait. Real transports (ADB, QMP, console) implement that
//! trait; tests use a fake channel.

use async_trait::async_trait;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
use thiserror::Error;

/// An error from the boot-detection helper itself.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BootError {
    /// The supplied configuration is invalid.
    #[error("invalid boot detection configuration: {0}")]
    InvalidConfig(String),
    /// The console transport failed.
    #[error("guest console error: {0}")]
    Console(String),
}

/// The outcome of one boot-detection run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootOutcome {
    /// The guest reported a completed boot.
    Completed {
        /// The property that reported completion.
        property: String,
        /// The property value.
        value: String,
    },
    /// Boot did not complete (timeout, transport failure, or guest marker).
    Failed {
        /// Why boot failed.
        reason: String,
        /// The last property polled, if any.
        last_property: Option<String>,
        /// The last property value, if any.
        last_value: Option<String>,
        /// Recent console output, if available.
        console_tail: String,
    },
    /// Boot detection was disabled by configuration.
    Skipped,
}

/// Configuration for [`detect_boot`].
#[derive(Debug, Clone)]
pub struct BootDetectionConfig {
    /// Whether boot detection runs at all.
    pub enabled: bool,
    /// Maximum time to wait for boot completion.
    pub timeout: Duration,
    /// Maximum time to wait for the guest transport (for example ADB).
    pub transport_timeout: Duration,
    /// Delay between poll attempts.
    pub poll_interval: Duration,
    /// Primary boot-completion property name.
    pub primary_property: String,
    /// Fallback property name for images below API 28.
    pub fallback_property: String,
    /// Console marker that reports a completed boot.
    pub completed_marker: String,
    /// Console marker that reports a failed boot.
    pub failed_marker: String,
}

impl Default for BootDetectionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout: Duration::from_secs(300),
            transport_timeout: Duration::from_secs(60),
            poll_interval: Duration::from_secs(2),
            primary_property: "sys.boot_completed".to_owned(),
            fallback_property: "dev.bootcomplete".to_owned(),
            completed_marker: "VIRTUAL_DEVICE_BOOT_COMPLETED".to_owned(),
            failed_marker: "VIRTUAL_DEVICE_BOOT_FAILED".to_owned(),
        }
    }
}

impl BootDetectionConfig {
    /// Validates this configuration.
    ///
    /// # Errors
    ///
    /// Returns [`BootError::InvalidConfig`] when an enabled configuration has
    /// a zero timeout or poll interval.
    pub fn validate(&self) -> Result<(), BootError> {
        if self.enabled {
            if self.timeout.is_zero() {
                return Err(BootError::InvalidConfig(
                    "timeout must be greater than zero when enabled".to_owned(),
                ));
            }
            if self.poll_interval.is_zero() {
                return Err(BootError::InvalidConfig(
                    "poll interval must be greater than zero".to_owned(),
                ));
            }
            if self.transport_timeout.is_zero() {
                return Err(BootError::InvalidConfig(
                    "transport timeout must be greater than zero when enabled".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// A channel to the guest used by [`detect_boot`].
#[async_trait]
pub trait GuestChannel: Send {
    /// Waits for the guest transport to become available.
    async fn wait_for_transport(&mut self, timeout: Duration) -> Result<(), BootError>;

    /// Reads a guest property value, if it is available.
    async fn get_property(&mut self, name: &str) -> Result<Option<String>, BootError>;

    /// Returns recent console output.
    async fn console_tail(&mut self) -> Result<String, BootError>;
}

/// Largest console tail returned by [`ConsoleLogChannel`], in bytes.
const MAX_CONSOLE_TAIL_BYTES: u64 = 64 * 1024;

/// A [`GuestChannel`] backed by a serial console log file.
///
/// The kernel console writes boot markers to this file when QEMU is started
/// with `-serial file:<path>`. Properties are not available over this channel.
#[derive(Debug, Clone)]
pub struct ConsoleLogChannel {
    path: PathBuf,
}

impl ConsoleLogChannel {
    /// Creates a channel that reads the console log at `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

fn read_tail(path: &Path, max_bytes: u64) -> Result<String, BootError> {
    let mut file = std::fs::File::open(path).map_err(|error| {
        BootError::Console(format!(
            "could not open console log {}: {error}",
            path.display()
        ))
    })?;
    let len = file
        .metadata()
        .map_err(|error| BootError::Console(format!("could not inspect console log: {error}")))?
        .len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes))
            .map_err(|error| BootError::Console(format!("could not seek console log: {error}")))?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| BootError::Console(format!("could not read console log: {error}")))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[async_trait]
impl GuestChannel for ConsoleLogChannel {
    async fn wait_for_transport(&mut self, timeout: Duration) -> Result<(), BootError> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if self.path.is_file() {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(BootError::Console(format!(
                    "console log did not appear: {}",
                    self.path.display()
                )));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn get_property(&mut self, _name: &str) -> Result<Option<String>, BootError> {
        Ok(None)
    }

    async fn console_tail(&mut self) -> Result<String, BootError> {
        read_tail(&self.path, MAX_CONSOLE_TAIL_BYTES)
    }
}

/// Detects boot completion through `channel`.
///
/// Stage A waits for the guest transport. Stage B polls the primary and
/// fallback boot-completion properties until one reports `1` or the timeout
/// expires. A failed-boot console marker ends detection immediately.
pub async fn detect_boot<C: GuestChannel>(
    channel: &mut C,
    config: &BootDetectionConfig,
) -> Result<BootOutcome, BootError> {
    config.validate()?;
    if !config.enabled {
        return Ok(BootOutcome::Skipped);
    }

    // Stage A: wait for transport (ADB or equivalent).
    if let Err(error) = channel.wait_for_transport(config.transport_timeout).await {
        return Ok(BootOutcome::Failed {
            reason: format!("guest transport did not become available: {error}"),
            last_property: None,
            last_value: None,
            console_tail: String::new(),
        });
    }

    let deadline = tokio::time::Instant::now() + config.timeout;
    let mut last_property: Option<String> = None;
    let mut last_value: Option<String> = None;

    loop {
        // Console markers take priority over property polling.
        if let Ok(tail) = channel.console_tail().await {
            if tail.contains(&config.failed_marker) {
                return Ok(BootOutcome::Failed {
                    reason: format!("console reported {}", config.failed_marker),
                    last_property,
                    last_value,
                    console_tail: tail,
                });
            }
            if tail.contains(&config.completed_marker) {
                return Ok(BootOutcome::Completed {
                    property: "console".to_owned(),
                    value: config.completed_marker.clone(),
                });
            }
        }

        // Poll primary, then fallback.
        for name in [&config.primary_property, &config.fallback_property] {
            match channel.get_property(name).await {
                Ok(Some(value)) => {
                    last_property = Some((*name).clone());
                    last_value = Some(value.clone());
                    if value.trim() == "1" {
                        return Ok(BootOutcome::Completed {
                            property: (*name).clone(),
                            value,
                        });
                    }
                }
                Ok(None) => {}
                Err(_) => {}
            }
        }

        if tokio::time::Instant::now() >= deadline {
            let tail = channel.console_tail().await.unwrap_or_default();
            return Ok(BootOutcome::Failed {
                reason: "boot did not complete before timeout".to_owned(),
                last_property,
                last_value,
                console_tail: tail,
            });
        }

        tokio::time::sleep(config.poll_interval).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Duration;

    struct FakeChannel {
        transport_ok: bool,
        primary_values: Vec<Option<String>>,
        fallback_values: Vec<Option<String>>,
        get_property_calls: Cell<usize>,
        console: String,
    }

    impl FakeChannel {
        fn new() -> Self {
            Self {
                transport_ok: true,
                primary_values: Vec::new(),
                fallback_values: Vec::new(),
                get_property_calls: Cell::new(0),
                console: String::new(),
            }
        }
    }

    #[async_trait]
    impl GuestChannel for FakeChannel {
        async fn wait_for_transport(&mut self, _timeout: Duration) -> Result<(), BootError> {
            if self.transport_ok {
                Ok(())
            } else {
                Err(BootError::InvalidConfig("transport unavailable".to_owned()))
            }
        }

        async fn get_property(&mut self, name: &str) -> Result<Option<String>, BootError> {
            let calls = self.get_property_calls.get();
            self.get_property_calls.set(calls + 1);
            let iteration = calls / 2;
            let values = if name == "sys.boot_completed" {
                &self.primary_values
            } else {
                &self.fallback_values
            };
            let value = values
                .get(iteration)
                .cloned()
                .flatten()
                .or_else(|| values.last().cloned().flatten());
            Ok(value)
        }

        async fn console_tail(&mut self) -> Result<String, BootError> {
            Ok(self.console.clone())
        }
    }

    #[tokio::test]
    async fn completes_on_primary_property() {
        let mut channel = FakeChannel::new();
        channel.primary_values = vec![Some("1".to_owned())];
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(1),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(1),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        assert_eq!(
            outcome,
            BootOutcome::Completed {
                property: "sys.boot_completed".to_owned(),
                value: "1".to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn completes_on_fallback_property() {
        let mut channel = FakeChannel::new();
        channel.primary_values = vec![None];
        channel.fallback_values = vec![Some("1".to_owned())];
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(1),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(1),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        assert_eq!(
            outcome,
            BootOutcome::Completed {
                property: "dev.bootcomplete".to_owned(),
                value: "1".to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn fails_on_timeout() {
        let mut channel = FakeChannel::new();
        channel.primary_values = vec![Some("0".to_owned())];
        let config = BootDetectionConfig {
            timeout: Duration::from_millis(50),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(10),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        match outcome {
            BootOutcome::Failed { reason, .. } => {
                assert!(reason.contains("timeout"), "unexpected reason: {reason}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn completes_on_completed_console_marker() {
        let mut channel = FakeChannel::new();
        channel.console = "VIRTUAL_DEVICE_BOOT_COMPLETED".to_owned();
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(1),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(1),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        assert_eq!(
            outcome,
            BootOutcome::Completed {
                property: "console".to_owned(),
                value: "VIRTUAL_DEVICE_BOOT_COMPLETED".to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn fails_on_failed_console_marker() {
        let mut channel = FakeChannel::new();
        channel.console = "VIRTUAL_DEVICE_BOOT_FAILED".to_owned();
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(1),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(1),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        match outcome {
            BootOutcome::Failed {
                reason,
                console_tail,
                ..
            } => {
                assert!(reason.contains("VIRTUAL_DEVICE_BOOT_FAILED"));
                assert!(console_tail.contains("VIRTUAL_DEVICE_BOOT_FAILED"));
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn fails_when_transport_unavailable() {
        let mut channel = FakeChannel::new();
        channel.transport_ok = false;
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(1),
            transport_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(1),
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        match outcome {
            BootOutcome::Failed { reason, .. } => {
                assert!(reason.contains("transport"));
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn skipped_when_disabled() {
        let mut channel = FakeChannel::new();
        let config = BootDetectionConfig {
            enabled: false,
            ..Default::default()
        };
        let outcome = detect_boot(&mut channel, &config).await.expect("detect");
        assert_eq!(outcome, BootOutcome::Skipped);
    }

    #[tokio::test]
    async fn console_log_channel_waits_and_reads_tail() {
        let path =
            std::env::temp_dir().join(format!("rustdroid-console-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut channel = ConsoleLogChannel::new(path.clone());
        assert!(
            channel
                .wait_for_transport(Duration::from_millis(50))
                .await
                .is_err()
        );
        std::fs::write(&path, "VIRTUAL_DEVICE_BOOT_COMPLETED").expect("write");
        assert!(
            channel
                .wait_for_transport(Duration::from_secs(1))
                .await
                .is_ok()
        );
        assert!(
            channel
                .console_tail()
                .await
                .expect("tail")
                .contains("VIRTUAL_DEVICE_BOOT_COMPLETED")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn invalid_config_returns_error() {
        let mut channel = FakeChannel::new();
        let config = BootDetectionConfig {
            timeout: Duration::from_secs(0),
            ..Default::default()
        };
        let result = detect_boot(&mut channel, &config).await;
        assert!(matches!(result, Err(BootError::InvalidConfig(_))));
    }
}
