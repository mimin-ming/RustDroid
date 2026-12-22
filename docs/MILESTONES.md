# Milestones

Status values: **Implemented**, **Tested**, **Verified on hardware**,
**Partially implemented**, **Planned**, **Blocked**.

| Milestone | Scope | Status on 2026-12-17 | Evidence or plan |
| --- | --- | --- | --- |
| M1 | Workspace, crate boundaries, shared types, errors, logging, CI, docs | Implemented and locally tested on Windows x64. Remote CI not run. | [M1 completion report](reports/M1_COMPLETION_REPORT.md) |
| M2 | CPU, virtualization, backend and permission detection | Implemented and locally tested on Windows x64; WHPX probe reported available on the local host. Linux KVM and macOS HVF hardware verification is blocked: no test hosts. Remote CI not run. | [M2 completion report](reports/M2_COMPLETION_REPORT.md) |
| M3 | QEMU discovery, process supervision, QMP, VM lifecycle | Implemented and tested locally on Windows x64 with a fake QEMU helper process and QEMU 11.2.0 under WHPX; the x86_64 real-QEMU lifecycle test passes. Linux, macOS, aarch64, and remote CI not run. | [M3 completion report](reports/M3_COMPLETION_REPORT.md) |
| M4 | Android image metadata, import, verification, profiles | Implemented (foundation) and locally tested on Windows x64 with synthetic images. Real Android image layouts and persistent VM storage are not implemented; they remain M5 work. | [ANDROID_IMAGES.md](ANDROID_IMAGES.md), [M4 completion report](reports/M4_COMPLETION_REPORT.md) |
| M5 | Android kernel and system boot, storage, display, boot detection | Partially implemented and locally tested on Windows x64. Boot-layout validation, storage helpers, extended QEMU args, boot detection, and `rustdroid boot` are implemented. The x86_64 real-QEMU console test passes with QEMU 11.2.0. An Android 11 x86_64 image prints kernel and `init` logs with `earlycon` but does not complete boot. aarch64 unverified. | [ANDROID_IMAGES.md](ANDROID_IMAGES.md), [STORAGE.md](STORAGE.md), [M5 completion report](reports/M5_COMPLETION_REPORT.md) |
| M6 | Guest GPU backend, display transport, pacing, scaling | Not started. | [GRAPHICS_ENGINE.md](GRAPHICS_ENGINE.md) |
| M7 | Keyboard, mouse, touch, multi-touch, gamepad | Not started. | [INPUT_SYSTEM.md](INPUT_SYSTEM.md) |
| M8 | ADB, APK install, file transfer, clipboard, networking, audio | Not started. | [NETWORKING.md](NETWORKING.md) |
| M9 | Camera, GPS, battery, sensors, shared folders | Not started. | [CRATE_STRUCTURE.md](CRATE_STRUCTURE.md) |
| M10 | Desktop dashboard, managers, settings, monitor, ADB console | Not started. | [ROADMAP.md](ROADMAP.md) |
| M11 | Device presets, custom hardware, cloning, import and export | Not started. | [ROADMAP.md](ROADMAP.md) |
| M12 | CPU, memory, graphics, I/O, startup and scheduling work | Not started. | [BENCHMARKING.md](BENCHMARKING.md) |
| M13 | Long-running, recovery, storage integrity, multi-instance and regression tests | Not started. | [TESTING.md](TESTING.md) |
| M14 | Windows, Linux and macOS packaging, upgrade and uninstall | Not started. | [ROADMAP.md](ROADMAP.md) |
| M15 | Compatibility, security, licensing, benchmarks, final docs | Not started. | [SECURITY.md](SECURITY.md), [LICENSING.md](LICENSING.md) |

## M1 verification record

Commands were run on 2026-12-16 in the project workspace on
`x86_64-pc-windows-gnu` with Rust 1.100.1:

```text
scripts/cargo.sh fmt --all --check
scripts/cargo.sh clippy --workspace --all-targets --all-features -- -D warnings
scripts/cargo.sh test --workspace --all-targets --all-features
scripts/cargo.sh build --workspace --release
scripts/cargo.sh run -q -p rustdroid-cli -- diagnostics
scripts/cargo.sh run -q -p rustdroid-cli -- diagnostics --json
```

The test run reports 25 passing tests: 7 unit tests in `rustdroid-core`, 14
public-interface tests in `rustdroid-core/tests/foundation.rs`, and 4
process-level tests in `apps/cli/tests/cli.rs`. The diagnostics command was run
and returned the expected Windows x86_64 snapshot. There is no GUI or VM
runtime in M1, so no hardware virtualization behavior can be verified yet.

The CI workflow is authored but has not run on GitHub. No Linux, macOS, Windows
ARM64, or hardware virtualization result is claimed for M1.

## M2 verification record

Commands were run on 2026-12-16 in the project workspace on
`x86_64-pc-windows-gnu` with Rust 1.100.1:

```text
scripts/cargo.sh fmt --all --check
scripts/cargo.sh clippy --workspace --all-targets --all-features -- -D warnings
scripts/cargo.sh test --workspace --all-targets --all-features
scripts/cargo.sh build --workspace --release
scripts/cargo.sh run -q -p rustdroid-cli -- doctor
scripts/cargo.sh run -q -p rustdroid-cli -- doctor --json
```

The test run reports 40 passing tests. On the local Windows x64 host,
`doctor` reported `Status: available` and `WHvGetCapability(HypervisorPresent)`
returned `S_OK` with `HypervisorPresent = 1`; the command exited with code 0.
The firmware feature API reported `PF_VIRT_FIRMWARE_ENABLED = false`, which was
recorded as evidence and not used to override the successful WHPX API result.

Linux KVM and macOS Hypervisor.framework probes are implemented but were not run
on real hosts. Windows ARM64 was not run. The GitHub Actions workflow is
authored but has not run on GitHub. No VM or QEMU process was launched in M2.

## M3 verification record

Commands were run on 2026-12-17 in the project workspace on
`x86_64-pc-windows-gnu` with Rust 1.100.1:

```text
scripts/cargo.sh fmt --all --check
scripts/cargo.sh clippy --workspace --all-targets --all-features -- -D warnings
scripts/cargo.sh test --workspace --all-targets --all-features
scripts/cargo.sh build --workspace --release
```

All commands exited with status 0. The test run reports 71 passing tests,
including 8 `rustdroid-vm` fake-backend lifecycle tests, 11 `rustdroid-qemu`
unit tests, and 11 fake-QEMU-helper backend tests. On 2026-12-22, with QEMU
11.2.0 installed on Windows x64, the gated x86_64 real-QEMU tests passed under
WHPX: QMP behavior, WHPX accelerator proof, loopback TCP transport, and the
lifecycle path are verified on that host. The Unix socket transport, KVM, HVF,
aarch64, and older QEMU builds remain unverified; see the completion report and
[PLATFORM_SUPPORT.md](PLATFORM_SUPPORT.md).

## M5 verification record

Commands were run on 2026-12-18 in the project workspace on
`x86_64-pc-windows-gnu`:

```text
scripts/cargo.sh fmt --all
scripts/cargo.sh clippy --workspace --all-targets --all-features -- -D warnings
scripts/cargo.sh test -p rustdroid-android -p rustdroid-storage -p rustdroid-vm -p rustdroid-qemu
```

All commands exited with status 0. Test counts: rustdroid-android 27,
rustdroid-storage 14, rustdroid-vm 17 (9 boot detection), rustdroid-qemu 15
unit + 14 backend + 2 real-QEMU, rustdroid-cli 2 unit + 6 boot_config + 13 CLI.
On 2026-12-22 with QEMU 11.2.0 and WHPX, the x86_64 real-QEMU console test
passed. An Android 11 x86_64 attempt printed kernel and `init` logs with
`earlycon` but failed in `recovery` and did not complete boot. See
[M5_COMPLETION_REPORT.md](reports/M5_COMPLETION_REPORT.md).

## Milestone completion rule

A milestone is complete only after the affected crates build, unit and
integration tests pass, applicable platform tests pass, and the result is
recorded with remaining limitations. Compilation alone is not completion. M2
and M3 also require verification on real hardware with the target hypervisor,
or an explicit **Blocked** status for each host that cannot be tested.
