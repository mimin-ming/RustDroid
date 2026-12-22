//! Structured logging setup for RustDroid processes.

use std::{fmt, fs, io, path::Path, path::PathBuf, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

use crate::error::CoreError;

/// A log level used in configuration and on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Very detailed diagnostic events.
    Trace,
    /// Debugging events for development.
    Debug,
    /// Normal operational events.
    Info,
    /// Recoverable problems and important warnings.
    Warn,
    /// Failures that need attention.
    Error,
}

impl LogLevel {
    /// Returns the lowercase configuration name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    /// Converts the setting to a [`tracing::Level`].
    #[must_use]
    pub const fn as_tracing(self) -> tracing::Level {
        match self {
            Self::Trace => tracing::Level::TRACE,
            Self::Debug => tracing::Level::DEBUG,
            Self::Info => tracing::Level::INFO,
            Self::Warn => tracing::Level::WARN,
            Self::Error => tracing::Level::ERROR,
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LogLevel {
    type Err = CoreError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "trace" => Ok(Self::Trace),
            "debug" => Ok(Self::Debug),
            "info" => Ok(Self::Info),
            "warn" => Ok(Self::Warn),
            "error" => Ok(Self::Error),
            _ => Err(CoreError::InvalidLogLevel {
                value: value.to_owned(),
            }),
        }
    }
}

/// The text layout of log records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// Human-readable records for a terminal.
    #[default]
    Pretty,
    /// Single-line human-readable records.
    Compact,
    /// One JSON object per record, for machine processing.
    Json,
}

/// The place where log records are written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LogDestination {
    /// Write records to standard error.
    #[default]
    Stderr,
    /// Append records to one file.
    File {
        /// The log file path. Missing parent directories are created at startup.
        path: PathBuf,
    },
}

/// Typed logging settings from configuration.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingSettings {
    /// The maximum level that is written.
    pub level: LogLevel,
    /// The record layout.
    pub format: LogFormat,
    /// The record destination.
    pub destination: LogDestination,
    /// Enable terminal color for standard-error output. File output is never colored.
    pub ansi: bool,
}

impl Default for LoggingSettings {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            format: LogFormat::Pretty,
            destination: LogDestination::Stderr,
            ansi: true,
        }
    }
}

/// An error found while installing the logging subscriber.
#[derive(Debug, Error)]
pub enum LoggingError {
    /// The log path has no final file name.
    #[error("log file path has no file name: {path}", path = .path.display())]
    InvalidLogPath {
        /// The rejected path.
        path: PathBuf,
    },

    /// The log directory could not be created.
    #[error("failed to create log directory {path}: {source}", path = .path.display())]
    CreateLogDir {
        /// The directory that could not be created.
        path: PathBuf,
        /// The operating-system error.
        #[source]
        source: io::Error,
    },

    /// A global subscriber was already installed in this process.
    #[error("failed to install global logger: {message}")]
    Install {
        /// The error text from the tracing subscriber.
        message: String,
    },
}

/// Keeps file-logging resources alive.
///
/// Keep this value alive for the full lifetime of the process. File output
/// uses a background writer. Dropping the guard flushes pending file records
/// and stops that writer.
#[must_use = "dropping the logging guard flushes and stops file logging"]
pub struct LoggingGuard {
    _file_guard: Option<WorkerGuard>,
}

impl fmt::Debug for LoggingGuard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LoggingGuard")
            .field("file_logging", &self._file_guard.is_some())
            .finish()
    }
}

/// Installs the process-wide [`tracing`] subscriber.
///
/// The function installs one subscriber for the current process. If the
/// selected destination is a file, missing parent directories are created and
/// the file is opened in append mode. File logging does not rotate the file.
///
/// # Errors
///
/// Returns [`LoggingError`] when the file path is invalid, its directory cannot
/// be created, or a global subscriber is already installed.
pub fn init_logging(settings: &LoggingSettings) -> Result<LoggingGuard, LoggingError> {
    let (writer, file_guard) = match &settings.destination {
        LogDestination::Stderr => (BoxMakeWriter::new(io::stderr), None),
        LogDestination::File { path } => {
            let file_name = path
                .file_name()
                .ok_or_else(|| LoggingError::InvalidLogPath { path: path.clone() })?;
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(directory).map_err(|source| LoggingError::CreateLogDir {
                path: directory.to_path_buf(),
                source,
            })?;
            let appender = tracing_appender::rolling::never(directory, file_name);
            let (non_blocking, guard) = tracing_appender::non_blocking(appender);
            (BoxMakeWriter::new(non_blocking), Some(guard))
        }
    };

    let ansi = settings.ansi && matches!(&settings.destination, LogDestination::Stderr);
    let builder = tracing_subscriber::fmt()
        .with_max_level(settings.level.as_tracing())
        .with_target(true)
        .with_ansi(ansi);

    let result = match settings.format {
        LogFormat::Pretty => builder.with_writer(writer).try_init(),
        LogFormat::Compact => builder.compact().with_writer(writer).try_init(),
        LogFormat::Json => builder
            .json()
            .flatten_event(true)
            .with_writer(writer)
            .try_init(),
    };

    result.map_err(|error| LoggingError::Install {
        message: error.to_string(),
    })?;

    Ok(LoggingGuard {
        _file_guard: file_guard,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn log_levels_parse_without_case_sensitivity() {
        assert_eq!("INFO".parse::<LogLevel>(), Ok(LogLevel::Info));
        assert_eq!(" debug ".parse::<LogLevel>(), Ok(LogLevel::Debug));
        assert!(matches!(
            "verbose".parse::<LogLevel>(),
            Err(CoreError::InvalidLogLevel { .. })
        ));
    }

    #[test]
    fn file_logging_writes_records_and_flushes_on_guard_drop() {
        let directory = tempdir().expect("temporary directory");
        let log_path = directory.path().join("nested").join("rustdroid.log");
        let settings = LoggingSettings {
            level: LogLevel::Info,
            format: LogFormat::Json,
            destination: LogDestination::File {
                path: log_path.clone(),
            },
            ansi: false,
        };

        let guard = init_logging(&settings).expect("logging should initialize");
        tracing::info!(answer = 42, "logging test event");
        drop(guard);

        let contents = fs::read_to_string(&log_path).expect("log file should exist");
        assert!(contents.contains("logging test event"), "log: {contents}");
        assert!(contents.contains("\"answer\""), "log: {contents}");
        assert!(contents.contains("42"), "log: {contents}");
    }
}
