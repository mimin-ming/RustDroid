# Testing

Status: M5. This document records what is tested now and what each later
category must prove. A successful build is never treated as proof of runtime
behavior.

## Commands

```bash
# Formatting check
cargo fmt --all --check

# Lint with warnings denied
cargo clippy --workspace --all-targets --all-features -- -D warnings

# Unit, integration and process-level CLI tests
cargo test --workspace --all-targets --all-features

# Optimized build
cargo build --workspace --release
```

On Windows GNU toolchains without `dlltool` on `PATH`, replace `cargo` with
`./scripts/cargo.sh`. See [BUILDING.md](BUILDING.md).

## Current tests

| Test group | Location | Count | What it covers |
| --- | --- | ---: | --- |
| Core unit tests | `crates/rustdroid-core/src/` | 7 | Android versions and API levels; VM state acceptance, rejection, recovery and active-backend states; log level parsing; real file logging with JSON output flushed by the guard. |
| Core public-interface tests | `crates/rustdroid-core/tests/foundation.rs` | 14 | Example config loading, TOML round trip, unknown fields, empty and nameless log paths, oversized input, missing file errors, defaults, VM identifier rules, transition errors, backend consistency, serde validation, diagnostic text. |
| Hypervisor policy tests | `crates/rustdroid-hypervisor/tests/policy.rs` | 9 | Every capability state and name, serialization, only `Available` permits start, probe-to-capability mapping, all guest architecture pairs and error, remediation for every state and backend, report construction, text and JSON output. |
| Device unit tests | `crates/rustdroid-device/src/` | 3 | Device profile compatibility rules. |
| Platform unit tests | `crates/rustdroid-platform/src/` | OS-specific | Constructed error mapping: Windows HRESULT access denied (4 tests on Windows); Linux open and ioctl errors (4 tests on Linux); macOS hypervisor codes (3 tests on macOS). |
| Platform probe shape test | `crates/rustdroid-platform/tests/host_probe.rs` | 1 | On-host probe returns a well-formed result; an available result has evidence. |
| CLI unit tests | `apps/cli/src/main.rs` | 2 | Exit code is 0 only for an available report and 1 for every other state; boot outcome exit code is 0 only for `Completed` or `Skipped`. |
| CLI boot-config tests | `apps/cli/tests/boot_config.rs` | 6 | Image and profile to `QemuBackendConfig`: cmdline, console log, drive pinning at PCI slot 1, aarch64 machine/CPU/console, incompatible device rejection. |
| CLI process tests | `apps/cli/tests/cli.rs` | 13 | Real `rustdroid` child process: text and JSON diagnostics, invalid log level, version flag, doctor and images/devices commands with coherent exit codes, invalid options exit 2. |
| VM controller tests | `crates/rustdroid-vm/tests/lifecycle.rs` | 8 | Deterministic fake backend: start, pause, resume, stop, invalid transitions, capability and architecture refusal, backend failures, status reconciliation, crash detection, forced stop. |
| VM boot detection tests | `crates/rustdroid-vm/src/boot.rs` | 9 | Completion on primary and fallback property, timeout, console completed and failed markers, unavailable transport, disabled detection, console log channel, invalid config. |
| Android image tests | `crates/rustdroid-android/src/` | 27 | Image metadata, manifests, import from directory and zip, checksums, host compatibility, boot-layout validation. |
| Storage tests | `crates/rustdroid-storage/src/` | 14 | Storage roots, path safety, atomic publish, SHA-256, free space, exclusive locking, qcow2 overlay creation. |
| QEMU unit tests | `crates/rustdroid-qemu/src/` | 15 | Version parsing, argument construction (native accelerator only, no `tcg`, kernel/ramdisk/drives/display, VNC TCP port to display number), QMP greeting, handshake, response ID correlation, interleaved events, QMP errors, malformed JSON, oversized message, timeout versus closed connection. |
| QEMU fake-helper tests | `crates/rustdroid-qemu/tests/qemu_backend.rs` | 14 | Compiled fake QEMU helper binary (`rustdroid-fake-qemu`): discovery through `PATH`, backend and controller lifecycle, capability refusal, TCG rejection, legacy accelerator query fallbacks, greeting hang timeout, early exit diagnostics, crash detection with exit code and stderr, forced termination. |
| Real QEMU tests (gated) | `crates/rustdroid-qemu/tests/real_qemu.rs` | 2 | Prints `SKIPPED` with the reason when no usable QEMU binary exists or the M2 capability is not `Available`; otherwise runs a lifecycle test and a console boot test. The console boot test boots a committed Linux kernel and initramfs with `-kernel`, `-initrd`, and `-append` on x86_64 or aarch64; its `/init` writes `VIRTUAL_DEVICE_BOOT_COMPLETED` to the serial console. Fixtures are in `tests/fixtures/boot/`. On the local Windows x64 host with QEMU 11.2.0 and WHPX, both tests passed and the x86_64 console test wrote and detected the marker. The aarch64 fixture is not run on x86_64 hosts. |
| **Total on Windows** | | **148** | All tests passed locally on 2026-12-22 with QEMU 11.2.0. The Linux and macOS platform unit tests do not compile on Windows and add 4 and 3 tests there. |

The local test run used Rust 1.100.1 on `x86_64-pc-windows-gnu`. No test result
from Linux, macOS, or Windows ARM64 is claimed. Real VM acceleration is
verified only on the local Windows x64 host with QEMU 11.2.0 and WHPX. The fake
QEMU helper does not prove real QEMU behavior, accelerator proof queries, or
QMP transport behavior. Those are covered by the gated real-QEMU tests on the
local Windows x64 host.

`cargo fmt --all --check`, Clippy with `-D warnings`, the workspace test command,
and `cargo build --workspace --release` all exited with status 0 in this
environment. `rustdroid doctor` and `doctor --json` were run manually and
reported WHPX available with exit code 0.

## Test categories over the project

| Category | Status | Required evidence when implemented |
| --- | --- | --- |
| Unit tests | Active in M1 | Deterministic tests close to the logic. |
| Integration tests | Active in M1 | Public APIs and real files/processes, not private mocks only. |
| VM lifecycle tests | Active with a fake backend, fake QEMU helper, and real QEMU on Windows x64 | Start, confirm running, pause, resume, stop, crash and recovery against real QEMU and real hardware. The real-QEMU lifecycle test passed on Windows x64 (QEMU 11.2.0, WHPX); Linux, macOS, and aarch64 are unverified. |
| Hypervisor tests | Active in M2; hardware matrix open | Constructed error mapping and probe policy tests run. Real KVM and HVF probes must still run on real hosts and be recorded per host. |
| Android boot tests | M5 in progress | Real supported image reaches detected boot completion; persistent data survives restart. The x86_64 Linux fixture console test passes; an Android 11 x86_64 attempt prints logs but fails in `recovery`, so no Android image has completed boot yet. |
| Graphics tests | M6 | Verified backend, real frame presentation, pacing, FPS limits, scaling and GPU failure. |
| Input tests | M7 | Real interaction tests for keys, pointer, multi-touch, focus loss and gamepad. |
| Network tests | M8 | Loopback-only ADB, port conflicts, cleanup, APK install and file transfer. |
| Storage tests | M4-M5 active; M13 for long-running | Checksums, path safety, locks, free space, qcow2 overlay creation. Full disk, corrupt data, and interrupted writes remain open. |
| Compatibility tests | M4, M15 | Image/profile/backend combinations with explicit pass, fail or unsupported result. |
| Performance benchmarks | M6, M12 | Before/after measurements with recorded hardware and workload. See [BENCHMARKING.md](BENCHMARKING.md). |
| Stress tests | M13 | Long-running multi-instance runs with resource and failure records. |
| Crash recovery tests | Active in M3 for fake backend and helper; M13 for long-running | Forced helper termination is tested: `Failed` state, exit code, stderr tail, cleanup, and child-process death on Windows. Real QEMU forced crash and restart after crash are not yet tested. |

## Hardware and platform testing

Hosted CI compilers and runners cannot prove native acceleration. CI records
build and non-accelerated tests. A result may claim hardware verification only
when it was run on a real host with the native backend enabled, and the report
names the OS, CPU, backend, QEMU version, and date.

If a test cannot run because virtualization is unavailable, the result is
**SKIPPED** or **BLOCKED** with the reason. It is not recorded as passed.

## GUI testing

M10 will test the desktop application by interacting with the running window:
dashboard state, device actions, image import, settings changes, and the ADB
console. Screenshots may be kept as extra evidence, but they do not replace real
interaction tests. No GUI exists in M1.

## Rules for test changes

- Do not delete an assertion to make a failure pass. Fix the cause.
- Keep process and external-tool tests independent of local paths.
- Tests must not require network access after dependencies are fetched.
- Use temporary directories for file tests and clean them up.
- Report exactly which commands ran, their exit status, and any skipped tests.
