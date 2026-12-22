# M2 Completion Report

Date: 2026-12-16
Scope: Hardware detection
Status: Implemented and tested locally on Windows x64. The Windows WHPX probe
reported `available` on the local host. Linux KVM and macOS HVF hardware
verification is blocked until test hosts are available. Remote CI is not run.
No VM or QEMU process was launched.

## 1. What was implemented

- `rustdroid-platform`: the only crate with OS FFI. It returns plain
  `ProbeOutcome` data with `ProbeState`, a detail string, evidence, and
  per-step `ProbeCheck` entries.
  - **Windows (WHPX)**: reads
    `IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED)`, loads
    `WinHvPlatform.dll` dynamically, resolves `WHvGetCapability`, and queries
    `WHvCapabilityCodeHypervisorPresent`. A missing DLL or export maps to
    `FeatureNotInstalled`; `E_ACCESSDENIED` maps to `PermissionDenied`; a
    present hypervisor with `S_OK` maps to `Available`. The firmware flag is
    evidence and does not override the WHPX API result.
  - **Linux (KVM)**: opens `/dev/kvm` read/write with a close-on-exec
    descriptor, maps open errors (`ENOENT`, `EACCES`/`EPERM`, device errors) to
    states, and requires `KVM_GET_API_VERSION` to return 12.
  - **macOS (Hypervisor.framework)**: reads `kern.hv_support` with `sysctl`,
    calls `hv_vm_create` with a null configuration, and immediately calls
    `hv_vm_destroy`. It creates no vCPU and no guest memory. `HV_DENIED` and
    `EPERM`/`EACCES` map to `PermissionDenied`; unsupported and resource errors
    map to `Unavailable`.
  - Unsupported build targets return `Unsupported`.
- `rustdroid-hypervisor`: `CapabilityState`, `CapabilityCheck`,
  `VirtualizationCapability`, `CompatibilityReport`, `remediation_for`,
  `guest_architecture_allowed`, `require_guest_architecture`, and
  `HypervisorError`. Only `Available` permits a future VM start. Cross-architecture
  guests return an explicit error and software CPU emulation is never offered.
  `CompatibilityReport::assess_host` probes the host and builds the report;
  `from_probe` supports tests with constructed probe outcomes.
- `rustdroid-cli`: added `rustdroid doctor [--json]`. Text output shows host,
  backend, status, detail, supported guest architectures, checks, evidence, and
  remediation. Exit codes are 0 for available, 1 for any other capability
  state, and 2 for invalid usage or internal errors. `diagnostics` is unchanged.
- Dependencies pinned in the workspace: `windows-sys = 0.101.0` (Windows) and
  `libc = 0.2.191` (Linux and macOS). `Cargo.lock` was updated.

### Plan deviation

The M2 plan said `rustdroid-platform` would depend on `rustdroid-core`. The
probe returns plain data and does not need a core type, so the dependency was
omitted to avoid an unused dependency. Host platform detection stays in
`rustdroid-hypervisor` through `HostPlatform::current()`.

## 2. Files added or changed

Added:

- `crates/rustdroid-platform/Cargo.toml`
- `crates/rustdroid-platform/src/lib.rs`
- `crates/rustdroid-platform/src/checks.rs`
- `crates/rustdroid-platform/src/windows.rs`
- `crates/rustdroid-platform/src/linux.rs`
- `crates/rustdroid-platform/src/macos.rs`
- `crates/rustdroid-platform/tests/host_probe.rs`
- `crates/rustdroid-hypervisor/Cargo.toml`
- `crates/rustdroid-hypervisor/src/lib.rs`
- `crates/rustdroid-hypervisor/tests/policy.rs`
- `docs/reports/M2_COMPLETION_REPORT.md`

Changed:

- `Cargo.toml`, `Cargo.lock`
- `apps/cli/Cargo.toml`, `apps/cli/src/main.rs`, `apps/cli/tests/cli.rs`
- `README.md`, `CHANGELOG.md`
- `docs/ARCHITECTURE.md`, `docs/CRATE_STRUCTURE.md`, `docs/MILESTONES.md`,
  `docs/ROADMAP.md`, `docs/PLATFORM_SUPPORT.md`, `docs/VIRTUALIZATION.md`,
  `docs/KNOWN_LIMITATIONS.md`, `docs/TESTING.md`, `docs/SECURITY.md`,
  `docs/LICENSING.md`, `docs/BUILDING.md`, `docs/plans/M2_HARDWARE_DETECTION.md`

## 3. Dependencies introduced

| Dependency | Pinned version | License | Minimum Rust | Used by |
| --- | --- | --- | --- | --- |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | 1.85 | `rustdroid-platform` on Windows |
| `libc` | 0.2.191 | MIT OR Apache-2.0 | 1.65 | `rustdroid-platform` on Linux and macOS |

Transitive licenses and security advisories are not audited yet.

## 4. Unsafe code

`rustdroid-platform` has one narrow `allow(unsafe_code)` attribute per platform
module. Each unsafe block has a `SAFETY:` comment that states the invariant.
`rustdroid-hypervisor` uses `#![forbid(unsafe_code)]`. The workspace lint stays
`unsafe_code = "deny"`.

## 5. Verification

Environment: Windows x64, Rust 1.100.1, `x86_64-pc-windows-gnu`, GNU
toolchain, 4 logical CPUs.

Commands run with `scripts/cargo.sh`:

```text
fmt --all --check
clippy --workspace --all-targets --all-features -- -D warnings
test --workspace --all-targets --all-features
build --workspace --release
run -q -p rustdroid-cli -- doctor
run -q -p rustdroid-cli -- doctor --json
```

All commands exited with status 0. The test run passed 40 tests:

| Suite | Passed | Failed |
| --- | ---: | ---: |
| `rustdroid-cli` unit tests | 1 | 0 |
| `rustdroid-cli` process tests | 7 | 0 |
| `rustdroid-core` unit tests | 7 | 0 |
| `rustdroid-core` integration tests | 14 | 0 |
| `rustdroid-hypervisor` integration tests | 9 | 0 |
| `rustdroid-platform` unit tests (Windows) | 1 | 0 |
| `rustdroid-platform` integration tests | 1 | 0 |
| **Total** | **40** | **0** |

Linux platform unit tests (4) and macOS platform unit tests (3) were not
compiled or run because this host is Windows.

Observed `rustdroid doctor` output on the local Windows x64 host:

```text
RustDroid doctor
Host: Windows x86_64
Backend: Windows Hypervisor Platform (WHPX)
Status: available
Detail: Windows Hypervisor Platform reports a running hypervisor
Supported guest architectures: x86_64
Checks:
- [unknown] windows-firmware-virtualization: firmware virtualization API reports enabled = false; the WHPX API result is used
- [available] windows-whpx-api: Windows Hypervisor Platform reports a running hypervisor
Evidence:
- IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) = false
- WHvGetCapability(HypervisorPresent) returned HRESULT 0x00000000, HypervisorPresent = 1, written bytes = 4
```

The command exited with code 0. `doctor --json` returned the same data with
fields `host`, `backend`, `capability` (`status`, `detail`, `evidence`,
`remediation`), `supported_guest_arches`, and `checks`.

The firmware feature API returned false while the WHPX API reported a running
hypervisor. The probe records both facts as evidence and uses the WHPX API
result for availability, because the firmware flag is not the authoritative
check. The firmware check is shown as `unknown` in this case.

## 6. Hardware verification status

| Host | Backend | Result | Evidence or reason |
| --- | --- | --- | --- |
| Windows x64 | WHPX | Probe passed: `Available` | Local host; `WHvGetCapability` returned `S_OK`, `HypervisorPresent = 1`. No VM launched. |
| Windows ARM64 | WHPX | Blocked | No test host. |
| Linux x64 | KVM | Blocked | Probe implemented; no Linux test host. |
| Linux ARM64 | KVM | Blocked | No test host. |
| macOS Intel | HVF | Blocked | Probe implemented; no macOS Intel test host. |
| macOS Apple Silicon | HVF | Blocked | Probe implemented; no Apple Silicon test host. |

No platform has a real VM acceleration result. That is M3 and later work.
The GitHub Actions workflow is authored but has not run on GitHub, so Linux
and macOS compilation is not yet confirmed.

## 7. Known limitations

- macOS code-signing entitlements are not inspected directly. The probe
  records the `hv_vm_create` result code, and `HV_DENIED` indicates a missing
  `com.apple.security.hypervisor` entitlement or invalid signature.
- Linux container and security-module denials are reported through the OS
  error codes that the open and ioctl calls return. The probe does not detect
  every denial mechanism.
- The macOS probe creates and destroys an empty VM in the checking process.
  M3 must confirm this is safe with the signed QEMU and packaged application.
- The probe proves host API availability only. It does not prove that a QEMU
  build supports the backend or that a guest can boot.
- Windows ARM64 guest support remains "where supported" until tested with a
  real QEMU build.
- No automated dependency-boundary check exists yet.
- Transitive licenses and security advisories are not audited yet.

## 8. Exit criteria status

| Criterion | Status |
| --- | --- |
| 1. Builds and checks pass on Windows, Linux, macOS CI | Partially met: Windows x64 passes locally; remote CI not run. |
| 2. Policy tests cover every state and architecture pairing | Met. |
| 3. `doctor` gives clear results and exit codes | Met for constructed states and the local host; Linux and macOS probes not run. |
| 4. No `Available` without API evidence and no software fallback | Met by code and tests; local Windows evidence observed. |
| 5. Hardware results recorded per platform, unavailable listed as blocked | Met: Windows x64 probe recorded; Linux, macOS, and ARM64 listed as blocked. |
| 6. Documentation updated | Met: platform, virtualization, limitations, milestones, testing, security, licensing, building, changelog, and this report. |

## 9. Next milestone

M3: QEMU integration. See
[M3_QEMU_INTEGRATION.md](../plans/M3_QEMU_INTEGRATION.md). M3 must use
`CompatibilityReport` and the M2 capability rules before launch, and must verify
that the actual QEMU binary accepts the native accelerator on real hosts.
