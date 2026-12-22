//! Linux KVM probe.

#[allow(unsafe_code)]
mod imp {
    use std::{fs::OpenOptions, io, os::fd::AsRawFd};

    use crate::checks::{ProbeCheck, ProbeOutcome, ProbeState};

    const DEVICE_PATH: &str = "/dev/kvm";

    /// `KVM_GET_API_VERSION` from `linux/kvm.h`: `_IO(KVMIO, 0x00)`.
    const KVM_GET_API_VERSION: libc::c_ulong = 0xAE00;
    const KVM_API_VERSION: libc::c_int = 12;

    pub(crate) fn probe() -> ProbeOutcome {
        let mut checks = Vec::new();
        let mut evidence = Vec::new();

        // Rust opens files with O_CLOEXEC by default on Unix.
        let file = match OpenOptions::new().read(true).write(true).open(DEVICE_PATH) {
            Ok(file) => file,
            Err(error) => {
                let state = map_open_error(&error);
                let detail = format!("could not open {DEVICE_PATH}: {error}");
                evidence.push(format!(
                    "open({DEVICE_PATH}, read/write) failed: {error} (os error {:?})",
                    error.raw_os_error()
                ));
                checks.push(ProbeCheck {
                    id: "linux-kvm-device",
                    state,
                    detail: detail.clone(),
                });
                return ProbeOutcome {
                    state,
                    detail,
                    evidence,
                    checks,
                };
            }
        };
        evidence.push(format!(
            "{DEVICE_PATH} opened read/write with a close-on-exec descriptor"
        ));
        checks.push(ProbeCheck {
            id: "linux-kvm-device",
            state: ProbeState::Available,
            detail: format!("{DEVICE_PATH} opened read/write"),
        });

        // SAFETY: file owns an open KVM file descriptor, and
        // KVM_GET_API_VERSION takes no argument and writes to no memory.
        let version = unsafe { libc::ioctl(file.as_raw_fd(), KVM_GET_API_VERSION, 0) };
        if version < 0 {
            let error = io::Error::last_os_error();
            let state = map_ioctl_error(&error);
            let detail = format!("KVM_GET_API_VERSION failed: {error}");
            evidence.push(format!(
                "ioctl(KVM_GET_API_VERSION) failed: {error} (os error {:?})",
                error.raw_os_error()
            ));
            checks.push(ProbeCheck {
                id: "linux-kvm-api-version",
                state,
                detail: detail.clone(),
            });
            return ProbeOutcome {
                state,
                detail,
                evidence,
                checks,
            };
        }

        evidence.push(format!("ioctl(KVM_GET_API_VERSION) returned {version}"));
        if version != KVM_API_VERSION {
            let state = ProbeState::Unavailable;
            let detail =
                format!("unexpected KVM API version {version}; expected {KVM_API_VERSION}");
            checks.push(ProbeCheck {
                id: "linux-kvm-api-version",
                state,
                detail: detail.clone(),
            });
            return ProbeOutcome {
                state,
                detail,
                evidence,
                checks,
            };
        }

        let detail = format!("KVM API version {version} is available");
        checks.push(ProbeCheck {
            id: "linux-kvm-api-version",
            state: ProbeState::Available,
            detail: detail.clone(),
        });
        ProbeOutcome {
            state: ProbeState::Available,
            detail,
            evidence,
            checks,
        }
    }

    fn map_open_error(error: &io::Error) -> ProbeState {
        match error.kind() {
            io::ErrorKind::NotFound => ProbeState::Unavailable,
            io::ErrorKind::PermissionDenied => ProbeState::PermissionDenied,
            _ => match error.raw_os_error() {
                Some(libc::ENODEV) | Some(libc::ENXIO) => ProbeState::Unavailable,
                Some(libc::EACCES) | Some(libc::EPERM) => ProbeState::PermissionDenied,
                _ => ProbeState::Unknown,
            },
        }
    }

    fn map_ioctl_error(error: &io::Error) -> ProbeState {
        match error.raw_os_error() {
            Some(libc::EACCES) | Some(libc::EPERM) => ProbeState::PermissionDenied,
            Some(libc::ENODEV) | Some(libc::ENOTTY) | Some(libc::ENXIO) => ProbeState::Unavailable,
            _ => match error.kind() {
                io::ErrorKind::PermissionDenied => ProbeState::PermissionDenied,
                io::ErrorKind::NotFound => ProbeState::Unavailable,
                _ => ProbeState::Unknown,
            },
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn missing_device_maps_to_unavailable() {
            let error = io::Error::from_raw_os_error(libc::ENOENT);
            assert_eq!(map_open_error(&error), ProbeState::Unavailable);
        }

        #[test]
        fn denied_device_access_maps_to_permission_denied() {
            for code in [libc::EACCES, libc::EPERM] {
                let error = io::Error::from_raw_os_error(code);
                assert_eq!(map_open_error(&error), ProbeState::PermissionDenied);
                assert_eq!(map_ioctl_error(&error), ProbeState::PermissionDenied);
            }
        }

        #[test]
        fn hidden_or_unsupported_device_maps_to_unavailable() {
            for code in [libc::ENODEV, libc::ENXIO] {
                let error = io::Error::from_raw_os_error(code);
                assert_eq!(map_open_error(&error), ProbeState::Unavailable);
            }
            for code in [libc::ENODEV, libc::ENOTTY, libc::ENXIO] {
                let error = io::Error::from_raw_os_error(code);
                assert_eq!(map_ioctl_error(&error), ProbeState::Unavailable);
            }
        }

        #[test]
        fn unexpected_error_maps_to_unknown() {
            let error = io::Error::from_raw_os_error(libc::EMFILE);
            assert_eq!(map_open_error(&error), ProbeState::Unknown);
            assert_eq!(map_ioctl_error(&error), ProbeState::Unknown);
        }
    }
}

pub(crate) use imp::probe;
