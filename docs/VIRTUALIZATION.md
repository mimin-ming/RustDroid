# Virtualization

Status: M3 adds QEMU discovery, version checks, QMP control, process
supervision, and a verified VM lifecycle API. M5 adds Android boot arguments,
the `rustdroid boot` command, and console boot detection. On Windows x64,
QEMU 11.2.0 with WHPX passed the real-QEMU lifecycle and console boot tests.
An Android 11 x86_64 attempt reached `init` but did not complete boot. Linux,
macOS, and aarch64 hardware remain unverified. See
[M3_COMPLETION_REPORT.md](reports/M3_COMPLETION_REPORT.md).

## Non-negotiable rules

1. Use hardware virtualization only: WHPX on Windows, KVM on Linux, and
   Hypervisor.framework on macOS.
2. Use QEMU as the external VM execution and device-emulation backend. Do not
   write a hypervisor or CPU emulator.
3. Never silently fall back to software CPU emulation. Always pass the required
   hardware accelerator to QEMU and verify that QEMU accepted it.
4. Check the guest architecture against the host and backend before launch. Do
   not start a cross-architecture guest with TCG.
5. Report a VM as running only after QMP or another authoritative backend check
   confirms it. Process existence alone is not proof.
6. An unexpected QEMU exit is a failure. Record the exit status and useful
   diagnostics, release resources, and move the VM to `Failed`.
7. Management endpoints are local and access-restricted. They are never exposed
   publicly by default.

## What exists after M3

- `VirtualizationBackend`, `VmState`, and `VmId` in `rustdroid-core`.
- `rustdroid-platform` host probes and `rustdroid-hypervisor` capability report
  from M2.
- `rustdroid-vm`:
  - `VmBackend` async trait with `start`, `pause`, `resume`, `stop`, and
    `status`.
  - `VmController` as a serialized actor task: state changes run in one task,
    and public calls await the reply. `status()` reconciles backend state
    without racing a transition.
  - Start checks the M2 capability state and guest architecture before calling
    the backend. Refusal leaves the state unchanged.
  - Backend start, pause, resume, and stop failures move the VM to `Failed`.
  - An unexpected backend exit reported by `status()` moves the VM to `Failed`
    with the exit detail.
- `rustdroid-qemu`:
  - `discover_qemu` / `discover_qemu_in` find an explicit QEMU path or search
    `PATH` for `qemu-system-x86_64` or `qemu-system-aarch64` (`.exe` on
    Windows), validate it is a file, run `--version` without a shell, and parse
    the version line with distribution suffixes.
  - `build_qemu_args` builds arguments without a shell. It requires a native
    accelerator (`whpx`, `kvm`, `hvf`), rejects `tcg`, sets `-S` so the guest
    starts paused, and adds `-name rustdroid-<vm_id>` and the QMP endpoint.
  - `QmpClient` handles the greeting, `qmp_capabilities`, newline-delimited
    JSON, response ID correlation, events (64-entry bounded history), QMP
    errors, 1 MiB message limit, and timeouts.
  - `QmpEndpoint` / `QmpStream` use a Unix domain socket in the private runtime
    directory on Unix and loopback TCP `127.0.0.1` with an ephemeral port on
    Windows.
  - `QemuBackend` starts QEMU paused, connects QMP, verifies the active
    accelerator, sends `cont`, and confirms `query-status` is `running`.
    Pause and resume confirm through `query-status`. Stop sends `quit`, waits
    for exit, and forces termination after the shutdown timeout.

M5 extends the QEMU backend and arg builder for Android boot:

- `QemuBackendConfig` gains `vcpu_count`, `kernel`, `ramdisk`, `drives`, and
  `display`. `build_qemu_args` renders `-smp`, `-kernel`, `-initrd`, `-drive`,
  and `-vnc`/`-display`.
- `DisplayMode` is `None` or VNC on `127.0.0.1` only; VNC never binds a
  non-loopback address. The VNC port is a TCP port in `5900..=5999`; QEMU
  receives display number `port - 5900` (`-vnc 127.0.0.1:<display>`), so
  `--vnc-port 5901` listens on TCP 5901.
- `start_inner` validates memory and vCPU counts, kernel/ramdisk/drive file
  existence, and runs before QEMU discovery.
- `rustdroid-vm::boot::detect_boot` polls `sys.boot_completed` (fallback
  `dev.bootcomplete`) and console markers with a configurable timeout
  (default 300s).

`rustdroid boot` starts and stops one VM for a boot attempt; there is no
general VM management command yet. Real QEMU verification exists on Windows
x64 only.

## Accelerator proof

A command-line accelerator flag is not proof. After the QMP handshake, the
backend asks QEMU for the active accelerator with this chain:

1. `query-accelerators` (QEMU 10.2+ shape: `enabled` and `present`).
2. `query-accelerator` (QEMU 9.2+ shape: `name`).
3. `query-kvm` (KVM only).

If no query proves the expected native accelerator, start fails closed with
`AccelerationNotProven`, terminates QEMU, and cleans up. There is no retry with
software emulation. These response shapes are implemented from QEMU
documentation. The WHPX path was verified with QEMU 11.2.0 on Windows x64;
KVM and HVF remain unverified.

## QMP transport

- **Unix**: `unix:<runtime>/qmp.sock,server=on,wait=off` in the per-launch
  `tempfile` runtime directory.
- **Windows**: `tcp:127.0.0.1:<port>,server=on,wait=off` with an ephemeral
  port selected by binding loopback TCP port 0. The endpoint never binds a
  non-loopback address.

The plan asked to test whether a Windows QEMU build supports a Unix socket.
That experiment did not run. Windows uses loopback TCP, which passed with
QEMU 11.2.0. The Unix socket transport is unverified.

## Minimum QEMU version

`MINIMUM_QEMU_VERSION` is `6.2.0`. It was verified with QEMU 11.2.0 on
Windows x64; older builds and other platforms are unverified.

## Lifecycle rules

| From | Allowed next states |
| --- | --- |
| `Created` | `Starting` |
| `Starting` | `Running`, `Stopping`, `Failed` |
| `Running` | `Paused`, `Stopping`, `Failed` |
| `Paused` | `Running`, `Stopping`, `Failed` |
| `Stopping` | `Stopped`, `Failed` |
| `Stopped` | `Starting` |
| `Failed` | `Starting`, `Stopped` |

Repeated transitions such as `Running` to `Running` are rejected by
`VmState::transition`. The controller serializes all changes.

Stop behavior: send QMP `quit`, wait up to the shutdown timeout for exit. Normal
exit moves to `Stopped`. Timeout forces process termination and moves to
`Failed` with a detail that says forced termination was used. There is no guest
ACPI shutdown in M3.

Supervision: unexpected process exit is detected when `status()` or `stop()`
inspects the child and QMP fails. The resulting detail includes the exit code,
a bounded 8 KiB stderr tail, and recent QMP event names. QMP events are
recorded while waiting for command responses; they are diagnostics only and do
not drive lifecycle changes yet.

## Guest architecture policy

`rustdroid-hypervisor` allows only matching host and guest architectures:
`x86_64` on `x86_64` and `aarch64` on `aarch64`. Cross-architecture guests
return an explicit error. Windows ARM64 guest support remains "where
supported" until a real QEMU build with WHPX is verified.

## Capability probe details

- On the local Windows x64 host, `WHvGetCapability` returned `S_OK` with
  `HypervisorPresent = 1`, while
  `IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED)` returned false. The
  firmware flag is recorded as evidence, and the successful WHPX API result
  determines availability.
- The Linux probe checks `/dev/kvm`, read/write access, and the KVM API version.
- The macOS probe records `kern.hv_support` and the `hv_vm_create` and
  `hv_vm_destroy` return codes. It does not inspect code-signing entitlements.
  Real QEMU HVF use must still be tested with the exact signed binary.

## Error behavior

| Condition | Behavior |
| --- | --- |
| QEMU executable missing | Clear error with checked paths; no process starts. |
| QEMU version unparsable or too old | Error with the raw version line and required minimum; no process starts. |
| Accelerator unavailable | M2 capability error before launch; no process starts. |
| Guest architecture unsupported | Compatibility error before launch; no fallback. |
| QEMU rejects accelerator or cannot prove it | Terminate QEMU, clean up, start fails; VM ends in `Failed`. |
| QMP connection, handshake, or command timeout | Terminate QEMU, clean up, start fails; VM ends in `Failed`. |
| Malformed message or wrong response ID | Treat as protocol failure; terminate and clean up. |
| Unexpected QEMU exit | Move to `Failed` with exit code, stderr tail, and event names. |
| Stop timeout | Force termination, move to `Failed`, record forced termination. |

## Deferred decisions

- Confirm the minimum QEMU version and accepted version formats on real builds.
- Verify the QMP transport on real QEMU builds, including whether a Windows
  build supports Unix sockets.
- Verify `query-accelerators`, `query-accelerator`, and `query-kvm` response
  shapes on real QEMU builds and record which query each backend uses.
- Process-tree cleanup is implemented for the direct QEMU job or process group.
  Processes that escape that group or job, and a hard kill of RustDroid, can
  still leave descendants behind.
- Continuous supervision task for process exit and QMP events between commands.
- Cleanup of runtime directories after a hard crash of the RustDroid process.
