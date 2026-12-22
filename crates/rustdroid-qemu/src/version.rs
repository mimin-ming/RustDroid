//! QEMU version parsing and comparison.

use std::fmt;

use crate::error::QemuError;

/// A provisional minimum supported QEMU version.
///
/// The QMP commands used by M3 are old, but the accelerator query commands
/// depend on the build. This minimum must be confirmed against real QEMU
/// binaries before M3 is called hardware verified.
pub const MINIMUM_QEMU_VERSION: QemuVersion = QemuVersion::new(6, 2, 0);

/// A QEMU major.minor.patch version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QemuVersion {
    /// Major version.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Patch version.
    pub patch: u32,
}

impl QemuVersion {
    /// Creates a version value.
    #[must_use]
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

impl fmt::Display for QemuVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Parses the first line of `qemu-system-* --version` output.
///
/// The expected form is `QEMU emulator version X.Y.Z` with optional trailing
/// distribution text, such as `(qemu-9.2.0-1.fc41)`.
///
/// # Errors
///
/// Returns [`QemuError::UnparsableVersion`] with the raw line when the prefix
/// or numeric version is missing.
pub fn parse_version_line(line: &str) -> Result<QemuVersion, QemuError> {
    let trimmed = line.trim();
    let unparsable = || QemuError::UnparsableVersion {
        line: trimmed.to_owned(),
    };
    let rest = trimmed
        .strip_prefix("QEMU emulator version ")
        .ok_or_else(unparsable)?;
    let token = rest
        .split_whitespace()
        .next()
        .ok_or_else(unparsable)?
        .trim_end_matches(['.', ',', ';']);
    let mut parts = token.split('.');
    let major = parse_part(parts.next(), unparsable)?;
    let minor = parse_part(parts.next(), unparsable)?;
    let patch = match parts.next() {
        Some(part) => parse_part(Some(part), unparsable)?,
        None => 0,
    };
    if parts.next().is_some() {
        return Err(unparsable());
    }
    Ok(QemuVersion::new(major, minor, patch))
}

fn parse_part(part: Option<&str>, unparsable: impl Fn() -> QemuError) -> Result<u32, QemuError> {
    let text = part.ok_or_else(&unparsable)?;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(unparsable());
    }
    text.parse::<u32>().map_err(|_| unparsable())
}

/// Checks that a parsed version meets the minimum supported version.
///
/// # Errors
///
/// Returns [`QemuError::UnsupportedVersion`] when the version is too old.
pub fn check_supported(version: QemuVersion) -> Result<QemuVersion, QemuError> {
    if version < MINIMUM_QEMU_VERSION {
        Err(QemuError::UnsupportedVersion {
            found: version,
            minimum: MINIMUM_QEMU_VERSION,
        })
    } else {
        Ok(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_distribution_version_lines() {
        assert_eq!(
            parse_version_line("QEMU emulator version 9.2.0").expect("plain"),
            QemuVersion::new(9, 2, 0)
        );
        assert_eq!(
            parse_version_line("QEMU emulator version 9.2.0 (qemu-9.2.0-1.fc41)")
                .expect("fedora suffix"),
            QemuVersion::new(9, 2, 0)
        );
        assert_eq!(
            parse_version_line("QEMU emulator version 8.2.2 (Debian 1:8.2.2+ds-0+deb12u4)")
                .expect("debian suffix"),
            QemuVersion::new(8, 2, 2)
        );
        assert_eq!(
            parse_version_line("QEMU emulator version 10.2").expect("two parts"),
            QemuVersion::new(10, 2, 0)
        );
    }

    #[test]
    fn rejects_unparsable_lines_and_keeps_raw_text() {
        for line in [
            "qemu-system-x86_64 version 9.2.0",
            "QEMU emulator version",
            "QEMU emulator version banana",
            "",
        ] {
            let error = parse_version_line(line).expect_err("must reject");
            match error {
                QemuError::UnparsableVersion { line: raw } => {
                    assert_eq!(raw, line.trim());
                }
                other => panic!("unexpected error: {other}"),
            }
        }
    }

    #[test]
    fn version_comparison_and_minimum_check() {
        assert!(QemuVersion::new(9, 2, 0) > QemuVersion::new(6, 2, 0));
        assert!(check_supported(QemuVersion::new(9, 2, 0)).is_ok());
        assert!(check_supported(MINIMUM_QEMU_VERSION).is_ok());
        let error = check_supported(QemuVersion::new(6, 1, 9)).expect_err("too old");
        assert!(error.to_string().contains("6.1.9"));
    }
}
