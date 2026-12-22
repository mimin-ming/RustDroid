# M1 Completion Report

Date: 2026-12-16
Scope: Workspace and infrastructure
Status: Implemented and tested locally on Windows x64. Remote CI is not run.
No hardware virtualization behavior was tested.

## 1. What was implemented

- Cargo workspace with resolver 3, Rust edition 2024, minimum Rust 1.85, pinned
  direct dependencies, workspace lints, and an optimized release profile.
- Two real packages:
  - `rustdroid-core`: shared types, errors, strict TOML configuration,
    structured logging, and host/build diagnostics.
  - `rustdroid-cli`: the `rustdroid` binary with `diagnostics [--json]` and a
    global `--log-level` option.
- `rustdroid-core` shared types:
  - `HostOs`, `CpuArchitecture`, `HostPlatform`;
  - `VirtualizationBackend` with host mapping, display names, and QEMU
    accelerator names;
  - `AndroidVersion` for Android 10 through 16 with API-level mapping and
    validated deserialization;
  - `VmId` with length, character, first-character, and Windows device-name
    rules;
  - `VmState` with checked lifecycle transitions and active-backend rules.
- Typed errors: `CoreError`, `ConfigError`, and `LoggingError`, with path,
  source, and line/column context where applicable.
- Configuration: strict TOML, unknown-field rejection, defaults, 1 MiB input
  limit, log path validation, and a documented example file.
- Logging: `tracing` subscriber setup with trace through error levels, pretty,
  compact, and JSON formats, standard-error or append-only file output, no
  color in files, and a guard that flushes file records on drop.
- Diagnostics: `DiagnosticSnapshot` in text and JSON forms. The output states
  that virtualization availability is not probed.
- Tests: 25 tests across core unit tests, core public-interface integration
  tests, and child-process CLI tests.
- GitHub Actions CI workflow for Ubuntu, Windows, and macOS: formatting,
  Clippy with warnings denied, all tests, and release build.
- Documentation and plans: architecture, crate boundaries, roadmap, milestones,
  virtualization, platform support, images, graphics, input, networking,
  storage, security, licensing, testing, benchmarking, building, contributing,
  limitations, M2/M3 plans, changelog, and license.
- `scripts/cargo.sh` helper for Windows GNU toolchains that do not have
  `dlltool` and `gcc` on `PATH`.

## 2. Files created

Root:

- `Cargo.toml`, `Cargo.lock`
- `README.md`, `CHANGELOG.md`, `LICENSE`
- `.gitignore`, `.editorconfig`, `rustfmt.toml`

Automation and scripts:

- `.github/workflows/ci.yml`
- `scripts/cargo.sh`

Core crate:

- `crates/rustdroid-core/Cargo.toml`
- `crates/rustdroid-core/src/lib.rs`
- `crates/rustdroid-core/src/types.rs`
- `crates/rustdroid-core/src/error.rs`
- `crates/rustdroid-core/src/config.rs`
- `crates/rustdroid-core/src/logging.rs`
- `crates/rustdroid-core/src/diagnostics.rs`
- `crates/rustdroid-core/tests/foundation.rs`

CLI package:

- `apps/cli/Cargo.toml`
- `apps/cli/src/main.rs`
- `apps/cli/tests/cli.rs`

Configuration:

- `configs/rustdroid.example.toml`

Documentation:

- `docs/ARCHITECTURE.md`
- `docs/ROADMAP.md`
- `docs/MILESTONES.md`
- `docs/CRATE_STRUCTURE.md`
- `docs/VIRTUALIZATION.md`
- `docs/PLATFORM_SUPPORT.md`
- `docs/ANDROID_IMAGES.md`
- `docs/GRAPHICS_ENGINE.md`
- `docs/INPUT_SYSTEM.md`
- `docs/NETWORKING.md`
- `docs/STORAGE.md`
- `docs/SECURITY.md`
- `docs/LICENSING.md`
- `docs/TESTING.md`
- `docs/BENCHMARKING.md`
- `docs/BUILDING.md`
- `docs/CONTRIBUTING.md`
- `docs/KNOWN_LIMITATIONS.md`
- `docs/plans/M2_HARDWARE_DETECTION.md`
- `docs/plans/M3_QEMU_INTEGRATION.md`
- `docs/reports/M1_COMPLETION_REPORT.md`

## 3. Files modified

The project folder contained no source files before M1. Every file above was
created during M1. No pre-existing project file was overwritten. Within M1,
corrections were made to `Cargo.toml`, the core tests, test crate doc headers,
and the crate manifest before the final checks.

## 4. Architecture changes

- Established a virtual Cargo workspace with a leaf foundation crate and a
  separate command-line application.
- Declared layer and dependency rules for all planned crates in
  `docs/ARCHITECTURE.md` and `docs/CRATE_STRUCTURE.md`.
- Chose not to create empty planned crates. Only crates with real M1 work exist.
- Adopted strict typed configuration, typed errors, and a clear separation
  between build diagnostics and the future M2 hardware probes.
- Made "no silent software CPU emulation" explicit in architecture,
  virtualization, and plan documents.
- Existing crate graph: `rustdroid-cli` depends on `rustdroid-core`;
  `rustdroid-core` has no RustDroid dependency.

## 5. Dependencies introduced

Direct dependencies are pinned exactly in the workspace `Cargo.toml` and locked
in `Cargo.lock`.

| Dependency | Pinned version | License | Used by |
| --- | --- | --- | --- |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | core, CLI |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | core |
| `toml` | 1.2.3 | MIT OR Apache-2.0 | core |
| `tracing` | 0.1.45 | MIT | core |
| `tracing-appender` | 0.2.6 | MIT | core |
| `tracing-subscriber` | 0.3.24 | MIT | core |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | CLI |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | core tests, CLI |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 | CLI |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | core tests |

`Cargo.lock` contains 76 package entries resolved to versions compatible with
Rust 1.85. Transitive licenses and security advisories are not audited yet.

## 6. Tests executed

Environment:

- Host: Windows x64 (`windows/x86_64`), 4 logical CPUs, GNU Rust toolchain.
- Rust: `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1`.
- Host target: `x86_64-pc-windows-gnu`.
- Clippy component was installed during M1 setup. `rustfmt` was already present.

Commands run with `scripts/cargo.sh` (which adds the toolchain's self-contained
`dlltool` and `gcc` directory to `PATH` when missing):

```text
fmt --all
clippy --workspace --all-targets --all-features -- -D warnings
test --workspace --all-targets --all-features
build --workspace --release
run -q -p rustdroid-cli -- diagnostics
run -q -p rustdroid-cli -- diagnostics --json
```

The final formatting check, tests, Clippy run, release build, and diagnostics
runs all exited with status 0.

## 7. Test results

| Suite | Passed | Failed | Ignored |
| --- | ---: | ---: | ---: |
| `rustdroid-core` unit tests | 7 | 0 | 0 |
| `rustdroid-core` integration tests (`tests/foundation.rs`) | 14 | 0 | 0 |
| `rustdroid-cli` binary unit tests | 0 | 0 | 0 |
| `rustdroid-cli` process tests (`tests/cli.rs`) | 4 | 0 | 0 |
| **Total** | **25** | **0** | **0** |

Observed diagnostics output:

```text
RustDroid 0.1.0
Host: Windows x86_64
Expected virtualization backend: Windows Hypervisor Platform (WHPX)
Virtualization availability: not probed (hardware checks start in M2)
Logical CPUs: 4
Build profile: debug
```

The JSON mode returned valid JSON with `product`, `version`, `host_os`,
`host_arch`, `expected_virtualization_backend`, `logical_cpu_count`, and
`build_profile`.

### Environment issue found and resolved

The first build failed before RustDroid compilation with:

```text
error calling dlltool 'dlltool.exe': program not found
```

The compiler's `x86_64-pc-windows-gnu` target needs `dlltool.exe` and `gcc.exe`.
Both are present in the installed toolchain's `bin/self-contained` directory but
were not on this shell's `PATH`. Adding that directory made the build succeed.
`scripts/cargo.sh` now performs this step only when the tools are missing. Plain
`cargo` still fails in this shell for the same reason; this is an environment
requirement documented in `BUILDING.md`, not a source-code fix.

A `rust-toolchain.toml` with `channel = "stable"` was also tried and removed.
On this GNU-only machine, rustup resolved that request to the MSVC host triple
and began downloading a second toolchain. The repository does not pin one host
triple in a toolchain file. The accidentally added MSVC toolchain was removed,
leaving the original active toolchain unchanged.

## 8. Performance measurements

Not applicable in M1. No VM, renderer, or data path exists. No speedup or
performance claim is made. The release build passed, but compile time was not
benchmarked.

## 9. Known limitations

- Hardware virtualization is not detected. `diagnostics` reports the expected
  backend and explicitly says "not probed".
- No QEMU integration, QMP client, process supervision, or VM lifecycle
  controller exists.
- No Android image import, verification, kernel, system image, or boot exists.
- No graphics, input, ADB, networking, audio, peripherals, desktop UI, daemon,
  IPC server, or packaging exists.
- File logging does not rotate. One global logger is installed per process.
- No CLI command loads a configuration file yet. Config loading is tested at the
  library boundary.
- Only Windows x64 GNU was built and tested locally. Linux, macOS, Windows
  ARM64, Windows MSVC, and hardware virtualization are not verified.
- The GitHub Actions workflow has not been executed on GitHub.
- No explicit automated dependency-boundary check exists yet; the two-crate
  graph is checked directly.
- Direct dependency licenses are listed, but transitive licenses and advisories
  are not audited.
- No security contact is recorded yet for public release.

## 10. Remaining work

- M2: implement host capability probes, permission checks, compatibility report,
  and `rustdroid doctor`; verify on real WHPX, KVM, and HVF hosts.
- M3: implement QEMU discovery and version checks, QMP, process supervision, and
  verified VM lifecycle control.
- Continue in milestone order. Do not begin graphics, peripherals, or UI polish
  before the virtualization foundation is validated.

## 11. Next milestone

M2: Hardware detection. See
[M2_HARDWARE_DETECTION.md](../plans/M2_HARDWARE_DETECTION.md). After M2, proceed
to [M3_QEMU_INTEGRATION.md](../plans/M3_QEMU_INTEGRATION.md).

## Status summary

| Category | M1 result |
| --- | --- |
| Implemented | Workspace, core types and services, CLI diagnostics, tests, CI file, docs, M2/M3 plans. |
| Tested | 25 tests pass; Clippy with warnings denied passes; formatting passes; release build passes; CLI diagnostics observed. |
| Verified on hardware | Only the local Windows x64 build-and-test environment. No virtualization hardware verification. |
| Partially implemented | CI workflow is authored but not run remotely; platform support is not verified on Linux, macOS, or ARM64. |
| Planned | M2 through M15, including all VM, Android, graphics, input, network, UI, and packaging work. |
| Blocked | No M1 work is blocked. M2/M3 hardware verification depends on access to real Linux KVM, macOS HVF, and Windows WHPX hosts. |
