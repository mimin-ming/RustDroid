//! Validated core configuration.

use std::{fs, path::Path};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::logging::{LogDestination, LoggingSettings};

/// The largest configuration file RustDroid accepts, in bytes.
pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Configuration that is shared by RustDroid applications and services.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoreConfig {
    /// Logging settings.
    pub logging: LoggingSettings,
}

impl CoreConfig {
    /// Loads and validates a TOML configuration file.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when the file cannot be read, is too large,
    /// contains invalid TOML, has unknown fields, or fails validation.
    pub fn load_from_path(path: &Path) -> Result<Self, ConfigError> {
        let metadata = fs::metadata(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        if metadata.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge {
                origin: path.display().to_string(),
                limit: MAX_CONFIG_BYTES,
            });
        }
        let input = fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&input, &path.display().to_string())
    }

    /// Parses and validates a TOML string.
    ///
    /// `origin` names the source in error messages, such as a file path or
    /// `"inline"`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when the input is too large, is not valid TOML,
    /// has unknown fields, or fails validation.
    pub fn from_toml_str(input: &str, origin: &str) -> Result<Self, ConfigError> {
        if u64::try_from(input.len()).unwrap_or(u64::MAX) > MAX_CONFIG_BYTES {
            return Err(ConfigError::TooLarge {
                origin: origin.to_owned(),
                limit: MAX_CONFIG_BYTES,
            });
        }
        let config: Self = toml::from_str(input).map_err(|source| ConfigError::Parse {
            origin: origin.to_owned(),
            source,
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Checks values that TOML syntax alone cannot validate.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Validation`] when a value is invalid.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let LogDestination::File { path } = &self.logging.destination {
            if path.as_os_str().is_empty() {
                return Err(ConfigError::Validation {
                    message: "logging.destination.path must not be empty".to_owned(),
                });
            }
            if path.file_name().is_none() {
                return Err(ConfigError::Validation {
                    message: format!(
                        "logging.destination.path must include a file name: {}",
                        path.display()
                    ),
                });
            }
        }
        Ok(())
    }
}

/// An error found while loading or validating RustDroid configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The configuration file could not be read.
    #[error("failed to read configuration file {path}: {source}", path = .path.display())]
    Read {
        /// The file that could not be read.
        path: std::path::PathBuf,
        /// The operating-system error.
        #[source]
        source: std::io::Error,
    },

    /// The configuration input is larger than [`MAX_CONFIG_BYTES`].
    #[error("configuration from {origin} is larger than the {limit}-byte limit")]
    TooLarge {
        /// The source of the configuration.
        origin: String,
        /// The maximum accepted size in bytes.
        limit: u64,
    },

    /// The configuration is not valid TOML or contains unknown fields.
    #[error("failed to parse configuration from {origin}: {source}")]
    Parse {
        /// The source of the configuration.
        origin: String,
        /// The TOML parser error with line and column information.
        #[source]
        source: toml::de::Error,
    },

    /// The configuration parsed correctly but contains an invalid value.
    #[error("invalid configuration: {message}")]
    Validation {
        /// A description of the invalid value and the expected value.
        message: String,
    },
}
