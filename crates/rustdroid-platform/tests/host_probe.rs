//! On-host probe shape test.
//!
//! The result depends on the machine. The test accepts any well-formed result
//! and checks that an available result has evidence.

use rustdroid_platform::{ProbeState, probe_host};

#[test]
fn host_probe_is_well_formed() {
    let outcome = probe_host();
    assert!(!outcome.detail.is_empty(), "detail must not be empty");
    assert!(!outcome.checks.is_empty(), "checks must not be empty");
    for check in &outcome.checks {
        assert!(!check.id.is_empty(), "check id must not be empty");
        assert!(!check.detail.is_empty(), "check detail must not be empty");
    }
    if outcome.state == ProbeState::Available {
        assert!(
            !outcome.evidence.is_empty(),
            "an available probe must record evidence"
        );
    }
}
