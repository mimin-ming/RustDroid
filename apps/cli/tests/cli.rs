//! Process-level tests for the `rustdroid` command-line binary.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

use rustdroid_core::CpuArchitecture;

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustdroid"))
        .args(args)
        .output()
        .expect("rustdroid binary should start")
}

#[test]
fn diagnostics_text_reports_host_and_unprobed_backend() {
    let output = run_cli(&["diagnostics"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(stdout.contains("RustDroid 0.1.0"), "stdout: {stdout}");
    assert!(stdout.contains("Host: "), "stdout: {stdout}");
    assert!(
        stdout.contains("Expected virtualization backend:"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("not probed"), "stdout: {stdout}");
    assert!(stdout.contains("Build profile:"), "stdout: {stdout}");
}

#[test]
fn diagnostics_json_is_machine_readable() {
    let output = run_cli(&["diagnostics", "--json"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    assert_eq!(value["product"], "RustDroid");
    assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
    assert!(value["host_os"].is_string());
    assert!(value["host_arch"].is_string());
    assert!(value["expected_virtualization_backend"].is_string());
    assert!(
        value["logical_cpu_count"]
            .as_u64()
            .is_some_and(|count| count >= 1)
    );
}

#[test]
fn invalid_log_level_exits_with_a_clear_error() {
    let output = run_cli(&["--log-level", "verbose", "diagnostics"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 error output");
    assert!(stderr.contains("invalid log level"), "stderr: {stderr}");
    assert!(stderr.contains("trace"), "stderr: {stderr}");
}

#[test]
fn doctor_text_reports_checks_and_a_coherent_exit_code() {
    let output = run_cli(&["doctor"]);
    let code = output.status.code().expect("exit code");
    assert!(
        code == 0 || code == 1,
        "unexpected exit code {code}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(stdout.starts_with("RustDroid doctor"), "stdout: {stdout}");
    assert!(stdout.contains("Host: "), "stdout: {stdout}");
    assert!(stdout.contains("Backend: "), "stdout: {stdout}");
    assert!(stdout.contains("Status: "), "stdout: {stdout}");
    assert!(stdout.contains("Checks:"), "stdout: {stdout}");
    if code == 1 {
        assert!(stdout.contains("Remediation:"), "stdout: {stdout}");
    }
}

#[test]
fn doctor_json_is_machine_readable_and_matches_exit_code() {
    let output = run_cli(&["doctor", "--json"]);
    let code = output.status.code().expect("exit code");
    assert!(
        code == 0 || code == 1,
        "unexpected exit code {code}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    let status = value["capability"]["status"]
        .as_str()
        .expect("capability status");
    if status == "available" {
        assert_eq!(code, 0, "available host must exit 0");
    } else {
        assert_eq!(code, 1, "unavailable host must exit 1");
        assert!(
            value["capability"]["remediation"].is_string(),
            "an unavailable host needs remediation text"
        );
    }
    assert!(value["host"]["os"].is_string());
    assert!(value["host"]["arch"].is_string());
    assert!(value["backend"].is_string());
    assert!(value["capability"]["evidence"].is_array());
    assert!(value["supported_guest_arches"].is_array());
    assert!(value["checks"].is_array());
}

#[test]
fn doctor_rejects_an_unknown_option_with_usage_exit_code() {
    let output = run_cli(&["doctor", "--not-an-option"]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 error output");
    assert!(stderr.contains("--not-an-option"), "stderr: {stderr}");
}

#[test]
fn version_flag_reports_the_package_version() {
    let output = run_cli(&["--version"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "stdout: {stdout}"
    );
}

fn image_manifest(arch: &str, file: &str, data: &[u8]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join(file), data).expect("write");
    let hash = rustdroid_storage::sha256_file(&dir.path().join(file)).expect("hash");
    format!(
        r#"{{
  "name": "cli image",
  "android_version": 13,
  "architecture": "{arch}",
  "format": "raw",
  "source": "user",
  "files": [
    {{"path": "{file}", "size": {}, "sha256": "{hash}", "role": "system"}}
  ],
  "total_size": {}
}}"#,
        data.len(),
        data.len()
    )
}

fn write_image_dir(dir: &Path, arch: &str, data: &[u8]) {
    fs::write(dir.join("system.img"), data).expect("write");
    fs::write(
        dir.join("manifest.json"),
        image_manifest(arch, "system.img", data),
    )
    .expect("manifest");
}

fn write_image_zip(path: &Path, arch: &str, data: &[u8]) {
    let manifest = image_manifest(arch, "system.img", data);
    let file = fs::File::create(path).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    writer
        .start_file("manifest.json", zip::write::FileOptions::default())
        .expect("manifest entry");
    writer
        .write_all(manifest.as_bytes())
        .expect("manifest data");
    writer
        .start_file("system.img", zip::write::FileOptions::default())
        .expect("image entry");
    writer.write_all(data).expect("image data");
    writer.finish().expect("finish zip");
}

fn host_arch() -> CpuArchitecture {
    CpuArchitecture::current().expect("supported host architecture")
}

fn other_arch(arch: CpuArchitecture) -> CpuArchitecture {
    match arch {
        CpuArchitecture::X86_64 => CpuArchitecture::Aarch64,
        CpuArchitecture::Aarch64 => CpuArchitecture::X86_64,
    }
}

#[test]
fn images_import_directory_with_device_profile() {
    let source = tempfile::tempdir().expect("source");
    let store = tempfile::tempdir().expect("store");
    let arch = host_arch();
    write_image_dir(source.path(), arch.target_name(), b"system data");
    let device = format!("generic-{}", arch.target_name());
    let output = run_cli(&[
        "images",
        "import",
        source.path().to_str().expect("source path"),
        "--id",
        "cli-image",
        "--store",
        store.path().to_str().expect("store path"),
        "--device",
        &device,
        "--json",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    assert_eq!(value["id"], "cli-image");
    assert_eq!(value["name"], "cli image");
    assert_eq!(value["arch"], arch.target_name());
    assert!(
        store
            .path()
            .join("images")
            .join("cli-image")
            .join("system.img")
            .exists()
    );
}

#[test]
fn images_import_zip_archive() {
    let source = tempfile::tempdir().expect("source");
    let store = tempfile::tempdir().expect("store");
    let archive_path = source.path().join("image.zip");
    write_image_zip(&archive_path, host_arch().target_name(), b"system data");
    let output = run_cli(&[
        "images",
        "import",
        archive_path.to_str().expect("archive path"),
        "--id",
        "zip-image",
        "--store",
        store.path().to_str().expect("store path"),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        store
            .path()
            .join("images")
            .join("zip-image")
            .join("system.img")
            .exists()
    );
}

#[test]
fn images_import_rejects_incompatible_device_without_publishing() {
    let source = tempfile::tempdir().expect("source");
    let store = tempfile::tempdir().expect("store");
    let arch = host_arch();
    write_image_dir(source.path(), arch.target_name(), b"system data");
    let device = format!("generic-{}", other_arch(arch).target_name());
    let output = run_cli(&[
        "images",
        "import",
        source.path().to_str().expect("source path"),
        "--id",
        "bad-device-image",
        "--store",
        store.path().to_str().expect("store path"),
        "--device",
        &device,
    ]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("incompatible"), "stderr: {stderr}");
    assert!(
        !store
            .path()
            .join("images")
            .join("bad-device-image")
            .exists()
    );
}

#[test]
fn images_list_text_and_json_after_imports() {
    let source = tempfile::tempdir().expect("source");
    let store = tempfile::tempdir().expect("store");
    let arch = host_arch();
    write_image_dir(source.path(), arch.target_name(), b"system data");
    let output = run_cli(&[
        "images",
        "import",
        source.path().to_str().expect("source path"),
        "--id",
        "first-image",
        "--store",
        store.path().to_str().expect("store path"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let source2 = tempfile::tempdir().expect("source2");
    write_image_dir(source2.path(), arch.target_name(), b"system data 2");
    let output = run_cli(&[
        "images",
        "import",
        source2.path().to_str().expect("source path"),
        "--id",
        "second-image",
        "--store",
        store.path().to_str().expect("store path"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = run_cli(&[
        "images",
        "list",
        "--store",
        store.path().to_str().expect("store path"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(stdout.contains("first-image"), "stdout: {stdout}");
    assert!(stdout.contains("second-image"), "stdout: {stdout}");

    let output = run_cli(&[
        "images",
        "list",
        "--store",
        store.path().to_str().expect("store path"),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    let images = value.as_array().expect("array");
    assert_eq!(images.len(), 2);
}

#[test]
fn images_list_empty_store() {
    let store = tempfile::tempdir().expect("store");
    let output = run_cli(&[
        "images",
        "list",
        "--store",
        store.path().to_str().expect("store path"),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run_cli(&[
        "images",
        "list",
        "--store",
        store.path().to_str().expect("store path"),
        "--json",
    ]);
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(value.as_array().expect("array").len(), 0);
}

#[test]
fn devices_list_json_filters_by_arch() {
    let output = run_cli(&["devices", "list", "--json"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    assert_eq!(value.as_array().expect("array").len(), 2);

    let output = run_cli(&["devices", "list", "--arch", "x86_64", "--json"]);
    assert!(output.status.success());
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout should be valid JSON");
    let profiles = value.as_array().expect("array");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0]["name"], "generic-x86_64");
    assert_eq!(profiles[0]["guest_arch"], "x86_64");
}
