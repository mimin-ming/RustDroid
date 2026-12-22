//! macOS Hypervisor.framework probe.
//!
//! The probe calls `hv_vm_create` and immediately `hv_vm_destroy` in the
//! checking process. It creates no vCPU and no guest memory. The probe does
//! not inspect code-signing entitlements; it records the return code, where
//! `HV_DENIED` indicates a missing `com.apple.security.hypervisor` entitlement
//! or an invalid signature.

#[allow(unsafe_code)]
mod imp {
    use std::{ffi::c_void, io, mem::size_of, ptr};

    use crate::checks::{ProbeCheck, ProbeOutcome, ProbeState};

    const HV_SUCCESS: i32 = 0;
    const HV_NO_RESOURCES: i32 = 0xfae9_4005_u32 as i32;
    const HV_NO_DEVICE: i32 = 0xfae9_4006_u32 as i32;
    const HV_DENIED: i32 = 0xfae9_4007_u32 as i32;
    const HV_UNSUPPORTED: i32 = 0xfae9_400f_u32 as i32;

    #[link(name = "Hypervisor", kind = "framework")]
    unsafe extern "C" {
        fn hv_vm_create(config: *mut c_void) -> i32;
        fn hv_vm_destroy() -> i32;
    }

    pub(crate) fn probe() -> ProbeOutcome {
        let mut checks = Vec::new();
        let mut evidence = Vec::new();

        let hv_support = read_kern_hv_support();
        match hv_support {
            Some(value) => evidence.push(format!("sysctl kern.hv_support = {value}")),
            None => evidence.push(format!(
                "sysctl kern.hv_support failed: {}",
                io::Error::last_os_error()
            )),
        }
        let sysctl_state = match hv_support {
            Some(0) => ProbeState::Unavailable,
            Some(_) => ProbeState::Available,
            None => ProbeState::Unknown,
        };
        checks.push(ProbeCheck {
            id: "macos-hv-support",
            state: sysctl_state,
            detail: match hv_support {
                Some(value) => format!("kern.hv_support = {value}"),
                None => "kern.hv_support could not be read".to_owned(),
            },
        });

        // SAFETY: hv_vm_create accepts a null configuration (flag 0 on Intel).
        // The call creates an empty VM with no vCPU or guest memory, and it is
        // destroyed below in this same process.
        let created = unsafe { hv_vm_create(ptr::null_mut()) };
        let create_error = io::Error::last_os_error();
        evidence.push(format!(
            "hv_vm_create(NULL) returned 0x{:08X}",
            created as u32
        ));

        if created == HV_SUCCESS {
            // SAFETY: the call above created a VM in this process; this call
            // releases it.
            let destroyed = unsafe { hv_vm_destroy() };
            evidence.push(format!(
                "hv_vm_destroy() returned 0x{:08X}",
                destroyed as u32
            ));
            return if destroyed == HV_SUCCESS {
                let detail =
                    "Hypervisor.framework accepted hv_vm_create and hv_vm_destroy".to_owned();
                checks.push(ProbeCheck {
                    id: "macos-hypervisor-access",
                    state: ProbeState::Available,
                    detail: detail.clone(),
                });
                ProbeOutcome {
                    state: ProbeState::Available,
                    detail,
                    evidence,
                    checks,
                }
            } else {
                let state = ProbeState::Unknown;
                let detail = format!(
                    "hv_vm_create succeeded but hv_vm_destroy returned 0x{:08X}",
                    destroyed as u32
                );
                checks.push(ProbeCheck {
                    id: "macos-hypervisor-access",
                    state,
                    detail: detail.clone(),
                });
                ProbeOutcome {
                    state,
                    detail,
                    evidence,
                    checks,
                }
            };
        }

        let state = map_hv_error(created, create_error.raw_os_error(), hv_support);
        let detail = match state {
            ProbeState::PermissionDenied => format!(
                "Hypervisor.framework denied access (0x{:08X}, errno {:?}); \
                 check the com.apple.security.hypervisor entitlement and code signature",
                created as u32,
                create_error.raw_os_error()
            ),
            _ => format!(
                "hv_vm_create failed with 0x{:08X} (errno {:?})",
                created as u32,
                create_error.raw_os_error()
            ),
        };
        evidence.push(format!(
            "hv_vm_create errno = {:?}",
            create_error.raw_os_error()
        ));
        checks.push(ProbeCheck {
            id: "macos-hypervisor-access",
            state,
            detail: detail.clone(),
        });
        ProbeOutcome {
            state,
            detail,
            evidence,
            checks,
        }
    }

    fn read_kern_hv_support() -> Option<i32> {
        let mut value: libc::c_int = 0;
        let mut size = size_of::<libc::c_int>();
        // SAFETY: the name is a valid null-terminated string, and the value and
        // size pointers refer to initialized local variables of that type.
        let result = unsafe {
            libc::sysctlbyname(
                c"kern.hv_support".as_ptr(),
                ptr::from_mut(&mut value).cast::<c_void>(),
                &mut size,
                ptr::null_mut(),
                0,
            )
        };
        if result == 0 { Some(value) } else { None }
    }

    fn map_hv_error(code: i32, os_error: Option<i32>, hv_support: Option<i32>) -> ProbeState {
        if code == HV_DENIED || matches!(os_error, Some(libc::EPERM) | Some(libc::EACCES)) {
            ProbeState::PermissionDenied
        } else if code == HV_UNSUPPORTED
            || code == HV_NO_DEVICE
            || code == HV_NO_RESOURCES
            || hv_support == Some(0)
        {
            ProbeState::Unavailable
        } else {
            ProbeState::Unknown
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn denied_error_maps_to_permission_denied() {
            assert_eq!(
                map_hv_error(HV_DENIED, None, Some(1)),
                ProbeState::PermissionDenied
            );
            assert_eq!(
                map_hv_error(0xfae9_4001_u32 as i32, Some(libc::EPERM), Some(1)),
                ProbeState::PermissionDenied
            );
        }

        #[test]
        fn unsupported_error_or_unsupported_host_maps_to_unavailable() {
            assert_eq!(
                map_hv_error(HV_UNSUPPORTED, None, Some(1)),
                ProbeState::Unavailable
            );
            assert_eq!(
                map_hv_error(HV_UNSUPPORTED, None, Some(0)),
                ProbeState::Unavailable
            );
            assert_eq!(
                map_hv_error(HV_NO_DEVICE, None, Some(1)),
                ProbeState::Unavailable
            );
            assert_eq!(
                map_hv_error(HV_NO_RESOURCES, None, Some(1)),
                ProbeState::Unavailable
            );
        }

        #[test]
        fn unexpected_error_maps_to_unknown() {
            assert_eq!(
                map_hv_error(0xfae9_4001_u32 as i32, None, Some(1)),
                ProbeState::Unknown
            );
        }
    }
}

pub(crate) use imp::probe;
