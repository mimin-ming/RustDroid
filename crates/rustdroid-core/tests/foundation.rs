//! Public-interface tests for the M1 shared foundation.

use std::path::Path;

use rustdroid_core::{
    AndroidVersion, ConfigError, CoreConfig, CoreError, HostPlatform, LogDestination, LogFormat,
    LogLevel, LoggingSettings, MAX_CONFIG_BYTES, VirtualizationBackend, VmId, VmState,
};

#[test]
fn example_configuration_is_valid_and_matches_defaults() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs/rustdroid.example.toml");
    let config = CoreConfig::load_from_path(&path).expect("example config should load");
    assert_eq!(config, CoreConfig::default());
}

#[test]
fn file_logging_configuration_round_trips_through_toml() {
    let input = r#"
[logging]
level = "debug"
format = "json"
ansi = false

[logging.destination]
type = "file"
path = "logs/rustdroid.log"
"#;
    let config = CoreConfig::from_toml_str(input, "test").expect("config should parse");
    assert_eq!(config.logging.level, LogLevel::Debug);
    assert_eq!(config.logging.format, LogFormat::Json);
    assert!(!config.logging.ansi);
    assert_eq!(
        config.logging.destination,
        LogDestination::File {
            path: "logs/rustdroid.log".into()
        }
    );
}

#[test]
fn unknown_configuration_fields_are_rejected() {
    let error = CoreConfig::from_toml_str("[logging]\nlevl = \"debug\"\n", "test")
        .expect_err("a typo must not be ignored");
    assert!(matches!(error, ConfigError::Parse { .. }), "error: {error}");
}

#[test]
fn empty_log_file_path_is_rejected_by_validation() {
    let input = r#"
[logging.destination]
type = "file"
path = ""
"#;
    let error =
        CoreConfig::from_toml_str(input, "test").expect_err("an empty log path must be rejected");
    assert!(
        matches!(error, ConfigError::Validation { .. }),
        "error: {error}"
    );
}

#[test]
fn oversized_configuration_is_rejected_before_parsing() {
    let input = "x".repeat(usize::try_from(MAX_CONFIG_BYTES).expect("limit fits") + 1);
    let error = CoreConfig::from_toml_str(&input, "oversized").expect_err("input is too large");
    assert!(
        matches!(error, ConfigError::TooLarge { .. }),
        "error: {error}"
    );
}

#[test]
fn missing_configuration_file_reports_the_path() {
    let path = Path::new("this-file-does-not-exist-rustdroid.toml");
    let error = CoreConfig::load_from_path(path).expect_err("file must not exist");
    match error {
        ConfigError::Read { path: reported, .. } => assert_eq!(reported, path),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn configuration_defaults_use_stderr_logging() {
    let config = CoreConfig::default();
    assert_eq!(
        config.logging,
        LoggingSettings {
            level: LogLevel::Info,
            format: LogFormat::Pretty,
            destination: LogDestination::Stderr,
            ansi: true,
        }
    );
}

#[test]
fn vm_identifiers_accept_safe_names_only() {
    assert_eq!(
        VmId::new("pixel-9_api35").expect("valid id").as_str(),
        "pixel-9_api35"
    );
    assert_eq!("a".parse::<VmId>().expect("valid id").as_str(), "a");
    assert!(VmId::new("").is_err());
    assert!(VmId::new("../escape").is_err());
    assert!(VmId::new("has space").is_err());
    assert!(VmId::new("-leading").is_err());
    assert!(VmId::new("CON").is_err(), "Windows device names are unsafe");
    assert!(VmId::new("con").is_err(), "device name check ignores case");
    assert!(VmId::new(&"a".repeat(VmId::MAX_LEN + 1)).is_err());
}

#[test]
fn vm_state_transition_error_keeps_both_states() {
    let error = VmState::Created
        .transition(VmState::Running)
        .expect_err("cannot jump directly to running");
    assert_eq!(
        error,
        CoreError::InvalidStateTransition {
            from: VmState::Created,
            to: VmState::Running,
        }
    );
}

#[test]
fn host_platform_and_backend_are_consistent() {
    let host = HostPlatform::current().expect("test host should be supported");
    let backend = VirtualizationBackend::for_host(host.os);
    assert!(matches!(
        backend.qemu_accelerator_name(),
        "whpx" | "kvm" | "hvf"
    ));
    assert_eq!(host.os, HostPlatform::current().expect("stable host").os);
    assert_eq!(
        host.arch,
        HostPlatform::current().expect("stable host").arch
    );
}

#[test]
fn android_version_serde_uses_validation() {
    let valid: AndroidVersion = serde_json::from_str("13").expect("valid version");
    assert_eq!(valid.major(), 13);
    assert!(serde_json::from_str::<AndroidVersion>("17").is_err());
}

#[test]
fn vm_identifier_serde_uses_validation() {
    let valid: VmId = serde_json::from_str("\"phone-1\"").expect("valid identifier");
    assert_eq!(valid.as_str(), "phone-1");
    assert!(serde_json::from_str::<VmId>("\"../phone\"").is_err());
}

#[test]
fn host_diagnostics_include_expected_backend_without_probing() {
    let snapshot = rustdroid_core::DiagnosticSnapshot::collect().expect("snapshot");
    assert_eq!(snapshot.product, "RustDroid");
    assert_eq!(snapshot.version, env!("CARGO_PKG_VERSION"));
    assert!(snapshot.logical_cpu_count >= 1);
    let text = snapshot.render_text();
    assert!(text.contains("not probed"), "text: {text}");
    assert!(text.contains(snapshot.expected_virtualization_backend.display_name()));
}

#[test]
fn log_file_path_without_a_name_is_rejected_by_validation() {
    let input = "[logging.destination]\ntype = \"file\"\npath = \"/\"\n";
    let error =
        CoreConfig::from_toml_str(input, "test").expect_err("a root directory is not a log file");
    assert!(
        matches!(error, ConfigError::Validation { .. }),
        "error: {error}"
    );
}
