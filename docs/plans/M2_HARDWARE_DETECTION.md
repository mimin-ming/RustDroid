# M2 Implementation Plan: Hardware Detection

Status: implemented. See [M2 completion report](../reports/M2_COMPLETION_REPORT.md).
Hardware verification is done only for Windows x64 WHPX; Linux KVM and macOS
HVF verification is blocked until real test hosts are available.

## Goal

Tell the user, with evidence, whether this host can run an Android VM with
native hardware virtualization. Detect the CPU architecture, the required
backend, its actual availability, and permission or configuration problems.
Give an actionable reason for every failure. M2 does not launch QEMU.

## Prerequisites

- M1 foundation: `HostOs`, `CpuArchitecture`, `HostPlatform`,
  `VirtualizationBackend`, typed errors, logging, and diagnostics.
- Real test hosts for Windows x64 (WHPX), Linux x64 (KVM), and macOS (HVF).
  Hosted CI alone is not sufficient for hardware verification.
- A decision on the OS API bindings listed under Dependencies.

## Scope

In scope:

- Host architecture and logical CPU count.
- Backend availability for the current OS.
- Firmware virtualization state where the OS exposes it.
- Permission and feature-installation failures.
- Guest architecture compatibility rules.
- A compatibility report and `rustdroid doctor` command with text and JSON
  output and deterministic exit codes.

Out of scope:

- QEMU discovery, QEMU execution, and QMP. Those are M3.
- Android images and VM configuration. Those are M4/M5.
- Claiming that a guest can boot. M2 checks host capability only.

## Crates and boundaries

M2 creates two real crates:

1. **`rustdroid-platform`**: OS-specific probes and error mapping. It is the
   only new crate that uses OS APIs and FFI. It depends on `rustdroid-core`.
   It returns plain data; it does not print or decide the user message.
2. **`rustdroid-hypervisor`**: platform-independent compatibility policy. It
   depends on `rustdroid-core` and `rustdroid-platform`. It turns a probe into
   a `CompatibilityReport`, applies guest architecture rules, and owns
   remediation text. It must never return a software-emulation fallback.

`rustdroid-cli` adds `rustdroid doctor [--json]`. The existing `diagnostics`
command stays as a snapshot of host and build data. `diagnostics` may show the
M2 capability summary only if it clearly separates it from build data.

## Capability model

Use explicit states instead of a boolean:

| State | Meaning |
| --- | --- |
| `Available` | The required API is present and the probe succeeded. |
| `Unavailable` | The backend or required device is not present. |
| `DisabledInFirmware` | Firmware reports virtualization is disabled. |
| `FeatureNotInstalled` | The OS feature is missing, such as Windows Hypervisor Platform. |
| `PermissionDenied` | The process lacks access, such as `/dev/kvm` permissions. |
| `Unsupported` | The host OS, CPU architecture, or backend combination is not supported. |
| `Unknown` | The probe could not determine the state; detail is required. |

A planned report shape (names may change in review):

```text
CompatibilityReport
  host: HostPlatform
  backend: VirtualizationBackend
  capability: VirtualizationCapability
    status: CapabilityState
    detail: String
    evidence: Vec<String>
    remediation: Option<String>
  supported_guest_arches: Vec<CpuArchitecture>
  checks: Vec<CapabilityCheck>   # each with id, status, detail
```

Rules:

- Only `Available` permits a future VM start to proceed to QEMU launch.
- `Unknown` is not success. It must include the failed probe and evidence.
- Evidence lists what was observed, not what was assumed. For example:
  "`/dev/kvm` opened read/write; KVM_GET_API_VERSION returned 12".
- Remediation is short and actionable. It must not run commands or change host
  settings.

## Per-platform probes

### Windows (WHPX)

1. Confirm the host is Windows x64 or ARM64 and record the build target.
2. Check firmware virtualization state with the OS processor feature API
   (`IsProcessorFeaturePresent` with `PF_VIRT_FIRMWARE_ENABLED`). Use it as
   evidence, not as the only answer.
3. Load the Windows Hypervisor Platform API and query hypervisor presence
   (`WHvGetCapability` with `WHvCapabilityCodeHypervisorPresent`). Map a present
   hypervisor to `Available` only if the WHPX API call itself succeeds.
4. Distinguish: Windows feature not installed, firmware virtualization disabled,
   API missing, and an access error returned by the WHPX call.
5. Do not require administrator rights for a read-only probe unless the API
   proves it is necessary. Report the actual error code and message.

Guest architectures: offer the host architecture on x64. For Windows ARM64,
guest support is "where supported" until a real `aarch64` QEMU build with WHPX
is verified in M3. Never mark cross-architecture guests as supported.

### Linux (KVM)

1. Check for `/dev/kvm`. `NotFound` means the device is unavailable; it does not
   prove the CPU lacks virtualization support.
2. Open `/dev/kvm` read/write with close-on-exec. `PermissionDenied` maps to
   `PermissionDenied` with a remediation about device access. Other errors map
   with their OS error code.
3. Call `KVM_GET_API_VERSION` and require the expected KVM API version (12).
   Record the returned value as evidence. A wrong or failed ioctl is an error,
   not a pass.
4. Check the minimum required KVM capability for creating a VM only through a
   documented API probe. Do not use CPU flag text as final proof. `/proc/cpuinfo`
   virtualization flags may be extra evidence, but a container or security
   module can still block KVM.
5. Parse container and permission failures from errno rather than guessing.

### macOS (Hypervisor.framework)

1. Check `kern.hv_support` with `sysctl` as supporting evidence.
2. Verify actual Hypervisor.framework access. A probe may need to call
   `hv_vm_create` and immediately `hv_vm_destroy`. Decide during M2 whether
   this is safe in the checking process and whether it must run in a short-lived
   child process to isolate a crash.
3. macOS entitlement and signing rules matter. A process without the hypervisor
   entitlement can fail even when the host supports HVF. Distinguish API
   unavailable, host unsupported, entitlement or permission failure, and other
   errors.
4. Record the signing or entitlement context in the evidence. M3 must also
   verify that the actual QEMU binary can use HVF, because the CLI process and
   the QEMU process can have different entitlements.
5. Verify on both Intel and Apple Silicon before claiming support. Do not infer
   one from the other.

## Guest architecture rules

Pure logic in `rustdroid-hypervisor`:

| Host architecture | Guest architecture | Result |
| --- | --- | --- |
| `x86_64` | `x86_64` | Allowed if the backend is available and M3 verifies QEMU support. |
| `aarch64` | `aarch64` | Allowed if the backend is available and M3 verifies QEMU support. |
| `x86_64` | `aarch64` | Unsupported: no software CPU emulation. |
| `aarch64` | `x86_64` | Unsupported: no software CPU emulation. |

WHPX on Windows ARM64 needs a separate verified result. Until then, it is not
listed as supporting either guest architecture beyond the general rule.

## CLI behavior

`rustdroid doctor` prints each check with state, detail, evidence, and
remediation. `--json` emits a machine-readable object with the same data.

Exit codes:

- `0`: required capability is available and the host is supported.
- `1`: the probe ran but capability is unavailable, disabled, missing, denied,
  or unsupported.
- `2`: invalid command usage or an internal probe error.

`doctor` must not start QEMU or change host settings. A nonzero exit code from
a lack of hardware virtualization is an expected diagnostic result, not a crash.

## Implementation steps

1. Define capability and report types in `rustdroid-hypervisor`; add pure tests
   for states, architecture rules, and "only Available permits start".
2. Create `rustdroid-platform` with a trait or interface for the probe and a
   host-selected implementation. Keep test doubles outside production paths.
3. Implement Windows WHPX probing behind `cfg(windows)`. Add FFI safety comments
   and narrow `unsafe` allowances in the specific module.
4. Implement Linux KVM probing behind `cfg(target_os = "linux")`. Prefer safe
   wrappers such as `rustix` if they cover the needed open and ioctl calls;
   otherwise use the smallest documented `libc` calls.
5. Implement macOS HVF probing behind `cfg(target_os = "macos")`. Verify
   linking, signing, and entitlement behavior on real hardware.
6. Map every probe result, including unexpected OS errors, into the capability
   model. No probe may panic or silently return `Available`.
7. Add `rustdroid doctor` and process-level CLI tests for success, failure,
   invalid usage, and valid JSON.
8. Run real-host verification and record results in `MILESTONES.md` and
   `PLATFORM_SUPPORT.md`.

## Dependencies to evaluate

Pin versions only when the code is added to the workspace. Candidates:

- Windows: `windows-sys` or `windows` with the WinHvPlatform bindings, chosen
  for maintained API coverage and target support.
- Linux: `rustix` for safe file descriptor and ioctl wrappers if sufficient;
  otherwise `libc` with a small, documented unsafe module.
- macOS: `libc` for `sysctl` plus a thin, reviewed Hypervisor.framework binding.
  Evaluate an existing maintained crate before writing FFI.
- CLI: existing `serde_json`; no new runtime framework is needed for M2.

## Test plan

- Unit tests for every capability state, error-to-state mapping, remediation,
  architecture compatibility, and report serialization.
- Platform error-mapping tests with constructed errors, not only real host
  results. These do not replace hardware tests.
- Process-level `rustdroid doctor` tests for text, JSON, and exit codes.
- On-host probe tests that accept either `Available` or a well-formed failure,
  but verify that `Available` has non-empty evidence and that no unexpected
  state is returned.
- Manual hardware verification matrix: Windows x64 WHPX, Linux x64 KVM, macOS
  Intel and Apple Silicon HVF, plus Windows ARM64 if hardware is available.
  Record pass, fail, or blocked with the exact reason and host details.

## Exit criteria

1. All affected crates build and Clippy and tests pass on Windows, Linux, and
   macOS CI, with the CI run recorded.
2. Pure policy tests cover every state and architecture pairing.
3. `rustdroid doctor` gives clear results and exit codes for available,
   disabled, missing, denied, and unsupported cases.
4. No path reports `Available` without successful API evidence, and no path
   offers software emulation as an alternative.
5. Hardware results are recorded for each claimed platform. Unavailable test
   hardware is listed as blocked, not passed.
6. Documentation updates: `PLATFORM_SUPPORT.md`, `VIRTUALIZATION.md`,
   `KNOWN_LIMITATIONS.md`, `MILESTONES.md`, and the M2 completion report.

## Risks and open questions

- WHPX API availability differs across Windows versions and editions. Verify
  the selected binding and the API error codes on real Windows 10 and 11.
- KVM access inside containers is often blocked by device cgroups or security
  modules. The report must explain that case without telling users to disable
  security controls blindly.
- macOS entitlement behavior differs between the checking process, QEMU, and a
  packaged app. M2 and M3 must test the real signed binaries.
- Windows ARM64 WHPX guest support is unverified and may be blocked by the
  available QEMU build. Record it honestly.
