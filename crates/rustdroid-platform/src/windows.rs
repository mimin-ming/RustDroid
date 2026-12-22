//! Windows WHPX probe.
//!
//! `WinHvPlatform.dll` is loaded dynamically so that a missing Windows
//! Hypervisor Platform feature is reported as a missing API instead of a
//! process load failure.

#[allow(unsafe_code)]
mod imp {
    use std::{ffi::c_void, mem::size_of, ptr};

    use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{
        IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED,
    };
    use windows_sys::core::BOOL;

    use crate::checks::{ProbeCheck, ProbeOutcome, ProbeState};

    type HResult = i32;

    /// `WHvGetCapability` from `WinHvPlatform.h`.
    type WHvGetCapabilityFn = unsafe extern "system" fn(i32, *mut c_void, u32, *mut u32) -> HResult;

    const WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT: i32 = 0;
    const S_OK: HResult = 0;
    const E_ACCESSDENIED: HResult = 0x8007_0005_u32 as HResult;

    pub(crate) fn probe() -> ProbeOutcome {
        let mut evidence = Vec::new();

        // SAFETY: IsProcessorFeaturePresent takes a constant feature identifier
        // and has no pointer arguments.
        let firmware_enabled = unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) } != 0;
        evidence.push(format!(
            "IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) = {firmware_enabled}"
        ));

        let (state, detail, api_check) = probe_whpx(firmware_enabled, &mut evidence);
        let firmware_check = firmware_check(firmware_enabled, state);
        ProbeOutcome {
            state,
            detail,
            evidence,
            checks: vec![firmware_check, api_check],
        }
    }

    fn firmware_check(firmware_enabled: bool, state: ProbeState) -> ProbeCheck {
        let (state, detail) = if firmware_enabled {
            (
                ProbeState::Available,
                "firmware virtualization API reports enabled = true",
            )
        } else if state == ProbeState::DisabledInFirmware {
            (
                ProbeState::DisabledInFirmware,
                "firmware virtualization API reports enabled = false",
            )
        } else {
            (
                ProbeState::Unknown,
                "firmware virtualization API reports enabled = false; the WHPX API result is used",
            )
        };
        ProbeCheck {
            id: "windows-firmware-virtualization",
            state,
            detail: detail.to_owned(),
        }
    }

    fn probe_whpx(
        firmware_enabled: bool,
        evidence: &mut Vec<String>,
    ) -> (ProbeState, String, ProbeCheck) {
        let library_name: Vec<u16> = "WinHvPlatform.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: library_name is a valid null-terminated UTF-16 string.
        let module: HMODULE = unsafe { LoadLibraryW(library_name.as_ptr()) };
        if module.is_null() {
            // SAFETY: GetLastError has no preconditions and is called directly
            // after the failed API call.
            let code = unsafe { GetLastError() };
            let detail = format!("failed to load WinHvPlatform.dll (Win32 error {code})");
            evidence.push(detail.clone());
            return (
                ProbeState::FeatureNotInstalled,
                "Windows Hypervisor Platform API (WinHvPlatform.dll) is not installed".to_owned(),
                api_check(ProbeState::FeatureNotInstalled, detail),
            );
        }

        // SAFETY: module is a valid module handle and the export name is a
        // null-terminated byte string.
        let procedure = unsafe { GetProcAddress(module, c"WHvGetCapability".as_ptr().cast()) };
        let Some(procedure) = procedure else {
            // SAFETY: module was returned by LoadLibraryW and is no longer used.
            let _ = unsafe { FreeLibrary(module) };
            let detail = "WinHvPlatform.dll does not export WHvGetCapability".to_owned();
            evidence.push(detail.clone());
            return (
                ProbeState::FeatureNotInstalled,
                detail.clone(),
                api_check(ProbeState::FeatureNotInstalled, detail),
            );
        };

        // SAFETY: GetProcAddress returned the address of WHvGetCapability,
        // whose signature is declared in WinHvPlatform.h as
        // HRESULT WHvGetCapability(WHV_CAPABILITY_CODE, VOID*, UINT32, UINT32*).
        let get_capability: WHvGetCapabilityFn = unsafe { std::mem::transmute(procedure) };

        let mut present: BOOL = 0;
        let mut written: u32 = 0;
        // SAFETY: the output buffer points to a BOOL of the stated size, and the
        // capability code requests that BOOL value.
        let result = unsafe {
            get_capability(
                WHV_CAPABILITY_CODE_HYPERVISOR_PRESENT,
                ptr::from_mut(&mut present).cast::<c_void>(),
                u32::try_from(size_of::<BOOL>()).unwrap_or(u32::MAX),
                &mut written,
            )
        };
        // SAFETY: module was returned by LoadLibraryW and is no longer used.
        let _ = unsafe { FreeLibrary(module) };

        evidence.push(format!(
            "WHvGetCapability(HypervisorPresent) returned HRESULT 0x{:08X}, \
             HypervisorPresent = {present}, written bytes = {written}",
            result as u32
        ));

        if result != S_OK {
            let state = map_hresult(result);
            let detail = if result == E_ACCESSDENIED {
                "WHvGetCapability was denied by the operating system".to_owned()
            } else {
                format!(
                    "WHvGetCapability failed with HRESULT 0x{:08X}",
                    result as u32
                )
            };
            return (state, detail.clone(), api_check(state, detail));
        }

        if present != 0 && written as usize >= size_of::<BOOL>() {
            let detail = "Windows Hypervisor Platform reports a running hypervisor".to_owned();
            (
                ProbeState::Available,
                detail.clone(),
                api_check(ProbeState::Available, detail),
            )
        } else if present != 0 {
            let detail = format!("WHvGetCapability returned an unexpected size: {written} bytes");
            (
                ProbeState::Unknown,
                detail.clone(),
                api_check(ProbeState::Unknown, detail),
            )
        } else if firmware_enabled {
            let detail = "the Windows hypervisor is not running".to_owned();
            (
                ProbeState::Unavailable,
                detail.clone(),
                api_check(ProbeState::Unavailable, detail),
            )
        } else {
            let detail =
                "firmware reports virtualization disabled and the Windows hypervisor is not running"
                    .to_owned();
            (
                ProbeState::DisabledInFirmware,
                detail.clone(),
                api_check(ProbeState::DisabledInFirmware, detail),
            )
        }
    }

    fn api_check(state: ProbeState, detail: String) -> ProbeCheck {
        ProbeCheck {
            id: "windows-whpx-api",
            state,
            detail,
        }
    }

    fn map_hresult(result: HResult) -> ProbeState {
        if result == E_ACCESSDENIED {
            ProbeState::PermissionDenied
        } else {
            ProbeState::Unknown
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn access_denied_hresult_maps_to_permission_denied() {
            assert_eq!(map_hresult(E_ACCESSDENIED), ProbeState::PermissionDenied);
            assert_eq!(map_hresult(0x8037_0300_u32 as HResult), ProbeState::Unknown);
        }
    }
}

pub(crate) use imp::probe;
