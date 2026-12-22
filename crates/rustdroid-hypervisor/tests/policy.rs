//! Public-interface tests for M2 hypervisor policy.

use rustdroid_core::{CpuArchitecture, HostPlatform, VirtualizationBackend};
use rustdroid_hypervisor::{
    CapabilityState, CompatibilityReport, HypervisorError, guest_architecture_allowed,
    remediation_for, require_guest_architecture,
};
use rustdroid_platform::{ProbeCheck, ProbeOutcome, ProbeState};

const ALL_STATES: [CapabilityState; 7] = [
    CapabilityState::Available,
    CapabilityState::Unavailable,
    CapabilityState::DisabledInFirmware,
    CapabilityState::FeatureNotInstalled,
    CapabilityState::PermissionDenied,
    CapabilityState::Unsupported,
    CapabilityState::Unknown,
];

const ALL_PROBE_STATES: [ProbeState; 7] = [
    ProbeState::Available,
    ProbeState::Unavailable,
    ProbeState::DisabledInFirmware,
    ProbeState::FeatureNotInstalled,
    ProbeState::PermissionDenied,
    ProbeState::Unsupported,
    ProbeState::Unknown,
];

const ALL_BACKENDS: [VirtualizationBackend; 3] = [
    VirtualizationBackend::Whpx,
    VirtualizationBackend::Kvm,
    VirtualizationBackend::HypervisorFramework,
];

fn outcome(state: ProbeState) -> ProbeOutcome {
    ProbeOutcome {
        state,
        detail: "constructed probe".to_owned(),
        evidence: vec!["constructed evidence".to_owned()],
        checks: vec![ProbeCheck {
            id: "test-check",
            state,
            detail: "constructed check".to_owned(),
        }],
    }
}

fn report(state: ProbeState) -> CompatibilityReport {
    let host = HostPlatform::current().expect("test host should be supported");
    CompatibilityReport::from_probe(host, outcome(state))
}

#[test]
fn capability_states_have_stable_names_and_serialize() {
    let expected = [
        (CapabilityState::Available, "available"),
        (CapabilityState::Unavailable, "unavailable"),
        (CapabilityState::DisabledInFirmware, "disabled_in_firmware"),
        (
            CapabilityState::FeatureNotInstalled,
            "feature_not_installed",
        ),
        (CapabilityState::PermissionDenied, "permission_denied"),
        (CapabilityState::Unsupported, "unsupported"),
        (CapabilityState::Unknown, "unknown"),
    ];
    for (state, name) in expected {
        assert_eq!(state.as_str(), name);
        assert_eq!(state.to_string(), name);
        assert_eq!(
            serde_json::to_string(&state).expect("state serializes"),
            format!("\"{name}\"")
        );
    }
}

#[test]
fn only_available_permits_vm_start() {
    for state in ALL_STATES {
        assert_eq!(
            state.allows_vm_start(),
            state == CapabilityState::Available,
            "state: {state}"
        );
    }
}

#[test]
fn every_probe_state_maps_to_the_same_capability_state() {
    for (probe, capability) in ALL_PROBE_STATES.into_iter().zip(ALL_STATES) {
        assert_eq!(CapabilityState::from(probe), capability);
    }
}

#[test]
fn guest_architectures_must_match_the_host() {
    assert!(guest_architecture_allowed(
        CpuArchitecture::X86_64,
        CpuArchitecture::X86_64
    ));
    assert!(guest_architecture_allowed(
        CpuArchitecture::Aarch64,
        CpuArchitecture::Aarch64
    ));
    assert!(!guest_architecture_allowed(
        CpuArchitecture::X86_64,
        CpuArchitecture::Aarch64
    ));
    assert!(!guest_architecture_allowed(
        CpuArchitecture::Aarch64,
        CpuArchitecture::X86_64
    ));
}

#[test]
fn mismatched_guest_architecture_returns_an_explicit_error() {
    assert_eq!(
        require_guest_architecture(CpuArchitecture::X86_64, CpuArchitecture::X86_64),
        Ok(())
    );
    let error = require_guest_architecture(CpuArchitecture::Aarch64, CpuArchitecture::X86_64)
        .expect_err("cross-architecture guest must fail");
    assert_eq!(
        error,
        HypervisorError::UnsupportedGuestArchitecture {
            host: CpuArchitecture::Aarch64,
            guest: CpuArchitecture::X86_64,
        }
    );
    assert!(error.to_string().contains("software CPU emulation"));
}

#[test]
fn remediation_exists_for_every_unavailable_state_and_backend() {
    for backend in ALL_BACKENDS {
        assert_eq!(remediation_for(backend, CapabilityState::Available), None);
        for state in ALL_STATES {
            if state == CapabilityState::Available {
                continue;
            }
            let text = remediation_for(backend, state)
                .unwrap_or_else(|| panic!("missing remediation for {backend} {state}"));
            assert!(!text.is_empty());
        }
    }
}

#[test]
fn report_from_available_probe_is_available_and_keeps_evidence() {
    let report = report(ProbeState::Available);
    assert!(report.is_available());
    assert_eq!(report.capability.status, CapabilityState::Available);
    assert_eq!(report.capability.remediation, None);
    assert_eq!(
        report.capability.evidence,
        vec!["constructed evidence".to_owned()]
    );
    assert_eq!(report.checks.len(), 1);
    assert_eq!(report.checks[0].id, "test-check");
    assert_eq!(
        report.supported_guest_arches,
        vec![report.host.arch],
        "only the host architecture is allowed"
    );
    assert_eq!(
        report.backend,
        VirtualizationBackend::for_host(report.host.os)
    );
}

#[test]
fn report_from_unavailable_probe_is_not_available_and_has_remediation() {
    for probe_state in ALL_PROBE_STATES {
        if probe_state == ProbeState::Available {
            continue;
        }
        let report = report(probe_state);
        assert!(!report.is_available(), "state: {probe_state:?}");
        assert!(
            report.capability.remediation.is_some(),
            "state: {probe_state:?}"
        );
    }
}

#[test]
fn report_text_and_json_contain_the_check_data() {
    let report = report(ProbeState::PermissionDenied);
    let text = report.render_text();
    assert!(text.starts_with("RustDroid doctor"), "text: {text}");
    assert!(text.contains("Status: permission_denied"), "text: {text}");
    assert!(text.contains("constructed evidence"), "text: {text}");
    assert!(text.contains("Remediation:"), "text: {text}");
    assert!(text.contains("test-check"), "text: {text}");

    let json = serde_json::to_value(&report).expect("report serializes");
    assert_eq!(json["capability"]["status"], "permission_denied");
    assert_eq!(json["capability"]["evidence"][0], "constructed evidence");
    assert!(json["capability"]["remediation"].is_string());
    assert!(json["checks"].is_array());
    assert!(json["supported_guest_arches"].is_array());
    assert!(json["host"]["os"].is_string());
    assert!(json["backend"].is_string());
}
