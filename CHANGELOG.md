# Changelog

All notable changes to RustDroid are recorded here. The project follows
[Semantic Versioning](https://semver.org/) after version 0.1.0.

## [Unreleased]

### Added

- `rustdroid-storage`, `rustdroid-android`, and `rustdroid-device`: managed
  storage paths, SHA-256 verification, atomic publishing, Android image
  metadata and validation, directory and zip archive import, architecture
  compatibility, and device profiles.
- `rustdroid images import` and `rustdroid devices list` CLI commands, with
  optional device profile binding and JSON output.
- Pinned `zip` 0.6.6 dependency (deflate only).
- `rustdroid-vm`: `VmBackend` trait, typed launch data, `BackendStatus`,
  `BackendError`, `VmError`, and the serialized `VmController` actor with
  capability and architecture checks.
- `rustdroid-qemu`: QEMU discovery and version probing, typed arguments that
  always pass a native accelerator and reject `tcg`, QMP client with bounded
  messages and event history, Unix socket and loopback TCP transport, and the
  `QemuBackend` process supervisor with verified start, pause, resume, stop,
  status, and crash reporting.
- Accelerator proof chain through `query-accelerators`, `query-accelerator`,
  and `query-kvm`, failing closed if no query proves the native accelerator.
- Fake QEMU helper binary and tests for lifecycle, protocol, timeout, crash,
  forced termination, and legacy accelerator query fallbacks, plus a gated
  real-QEMU test that prints `SKIPPED` when no QEMU binary exists.
- Pinned `tokio` 1.54.2 and `async-trait` 0.1.92 dependencies; `tempfile` is now
  also a runtime dependency of `rustdroid-qemu`.
- `rustdroid-platform`: read-only WHPX, KVM, and Hypervisor.framework probes with
  plain probe outcomes and per-step checks. OS code is isolated per host.
- `rustdroid-hypervisor`: `CapabilityState`, `VirtualizationCapability`,
  `CompatibilityReport`, guest architecture rules, and remediation text.
- `rustdroid doctor [--json]` with exit codes 0 (available), 1 (unavailable),
  and 2 (usage or internal error).
- Pinned `windows-sys` (Windows) and `libc` (Linux and macOS) dependencies.

### Known limitations

- Only the Windows x64 WHPX probe was run locally. KVM and Hypervisor.framework
  probes are not run yet.
- The macOS probe records the `hv_vm_create` result code but does not inspect
  code-signing entitlements.
- No QEMU process is started in M2.
- M3 was tested with a fake QEMU helper only. No real QEMU binary is installed
  on the local host, so real QEMU lifecycle and hardware verification are
  blocked. The minimum QEMU version (6.2.0) is provisional. Process-tree
  cleanup (Windows Job Objects, Unix process groups) is implemented and tested
  with the fake helper. A background supervisor is not implemented.

## [0.1.0] - 2026-12-16

### Added

- Cargo workspace with pinned direct dependencies and a committed `Cargo.lock`.
- `rustdroid-core` shared types: `HostOs`, `CpuArchitecture`,
  `HostPlatform`, `VirtualizationBackend`, `AndroidVersion`, `VmId`, and
  `VmState` with checked lifecycle transitions.
- Typed `CoreError`, `ConfigError`, and `LoggingError` errors.
- Strict TOML configuration with unknown-field rejection, a 1 MiB size limit,
  and validation of log file paths.
- Structured logging through `tracing` with pretty, compact, and JSON formats,
  standard-error or append-only file output, and a flush guard for file logs.
- `DiagnosticSnapshot` and the `rustdroid diagnostics [--json]` command.
- Unit tests, public-interface tests, and process-level CLI tests.
- GitHub Actions CI workflow for Linux, Windows, and macOS.
- Initial architecture, process, and planning documentation.
- `scripts/cargo.sh` helper for Windows GNU toolchains that lack `dlltool` on
  `PATH`.

### Known limitations

- Hardware virtualization is not probed yet. M2 adds capability checks.
- QEMU is not integrated yet. M3 adds process supervision and QMP.
- Android images cannot be imported or booted.
- Only Windows x64 with Rust 1.100.1 and the GNU toolchain was built and tested
  locally. The GitHub Actions workflow has not run yet.
