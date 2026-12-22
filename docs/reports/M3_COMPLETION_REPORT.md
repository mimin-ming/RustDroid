# M3 Completion Report

Date: 2026-12-17
Scope: QEMU integration (discovery and version checks, process supervision,
QMP, verified VM lifecycle control)
Status: Implemented and tested locally on Windows x64 with a fake QEMU helper
process. Real QEMU verification is **blocked**: no QEMU binary is installed on
the local host, so the gated real-QEMU test printed `SKIPPED`. No hardware
acceleration result exists for M3. Remote CI is not run.

## 1. What was implemented

- `rustdroid-vm`:
  - `VmBackend` async trait (`start`, `pause`, `resume`, `stop`, `status`) with
    `async-trait` so the backend is object-safe.
  - Typed `VmStartRequest`, `VmLaunch`, `BackendStatus` (`Running`, `Paused`,
    `Exited { exit_code, detail }`), `StopOutcome`, and `BackendError` with a
    short user message and separate developer detail.
  - `VmError` variants for core transition errors, capability refusal,
    architecture refusal, backend failures, and invalid requests.
  - `VmController`: one serialized actor task with an `mpsc` command queue and
    oneshot replies. Every state change uses `VmState::transition`. Capability
    and guest-architecture checks run before the backend starts and leave the
    state unchanged on refusal. `status()` reconciles backend status into
    `Running`, `Paused`, `Stopped`, or `Failed`; an unexpected backend exit
    moves the VM to `Failed` with the exit detail.
- `rustdroid-qemu`:
  - **Discovery and version**: `discover_qemu` / `discover_qemu_in` accept an
    explicit path or search `PATH` for `qemu-system-x86_64` or
    `qemu-system-aarch64` (`.exe` on Windows). It validates that the path is a
    file, runs `--version` directly without a shell with a timeout, parses the
    version line with distribution suffixes, and rejects missing, unreadable,
    or unparsable results with distinct errors. Missing binaries list the
    checked locations.
  - **Arguments**: `build_qemu_args` builds an argument list (no shell) with a
    required native accelerator (`whpx`, `kvm`, or `hvf`), never `tcg`, plus
    `-S`, `-name rustdroid-<vm_id>`, `-m`, optional `-machine`, and the QMP
    endpoint argument.
  - **QMP client**: `QmpClient<S>` over any async stream. Handles the greeting,
    `qmp_capabilities` handshake, newline-delimited JSON, response ID
    correlation, interleaved asynchronous events with a bounded 64-entry
    history, QMP error objects with class and description, and timeouts. It
    rejects malformed JSON, messages over 1 MiB, wrong or missing response IDs,
    EOF, and responses after a timeout. `send_quit` writes `quit` without
    waiting for a reply.
  - **Transport**: Unix domain socket in the private runtime directory on Unix;
    loopback TCP `127.0.0.1` with an ephemeral port on Windows. Connection
    retries until the connect timeout.
  - **Backend**: `QemuBackend` implements `VmBackend`. Start validates the M2
    capability and guest architecture, discovers QEMU, creates a private
    `tempfile` runtime directory, starts QEMU paused with stderr piped and a
    bounded 8 KiB tail reader, connects QMP, completes the handshake, verifies
    the active accelerator, sends `cont`, and confirms `query-status` is
    `running`. Pause, resume, and status confirm through `query-status`. Stop
    sends `quit`, waits for exit, and escalates to process kill after the
    shutdown timeout; forced termination ends in `Failed` with details.
    Unexpected exit ends in `Failed` with the exit code, stderr tail, and QMP
    event names. Runtime files, the QMP endpoint, and the stderr task are
    released on all paths.
  - **Accelerator proof**: `query-accelerators` (QEMU 10.2+ shape), then
    `query-accelerator` (QEMU 9.2+ shape), then `query-kvm` (KVM only). If none
    proves the expected accelerator, start fails closed with
    `AccelerationNotProven`. No software fallback exists.
- Tests:
  - `rustdroid-vm/tests/lifecycle.rs`: 8 tests with a deterministic fake
    backend covering start, pause, resume, stop, invalid transitions,
    capability and architecture refusal, backend failures, status
    reconciliation, crash detection, and forced stop.
  - `rustdroid-qemu` unit tests: version parsing, argument construction, and
    QMP framing, correlation, events, errors, malformed and oversized input,
    and timeout versus closed connection.
  - `rustdroid-qemu/tests/qemu_backend.rs`: 11 tests using a compiled fake QEMU
    helper binary (`rustdroid-fake-qemu`) with modes for normal operation,
    early exit, hanging greeting, ignored `quit`, forced crash, TCG reporting,
    and legacy accelerator query fallbacks. Tests cover discovery through
    `PATH`, backend and controller lifecycle, capability refusal, TCG
    rejection, legacy query fallbacks, hang timeout, early exit diagnostics,
    crash detection with exit code and stderr, and forced termination.
  - `rustdroid-qemu/tests/real_qemu.rs`: gated real-QEMU lifecycle test that
    prints `SKIPPED` with the reason when QEMU is missing or the M2 capability
    is not `Available`.

### Plan deviations

- `rustdroid-qemu` now depends on `rustdroid-platform` for process-tree
  ownership. The platform crate provides the Windows Job Object with
  kill-on-close and the Unix process-group kill helper; `rustdroid-qemu` still
  depends on `rustdroid-core`, `rustdroid-hypervisor`, and `rustdroid-vm`.
  Tokio still covers process spawning and sockets.
- `rustdroid-vm` depends on `rustdroid-hypervisor` as well as `rustdroid-core`
  so the controller can check the capability state and guest architecture
  before calling the backend.
- The minimum QEMU version is set to a provisional `6.2.0`. The plan says not
  to use a guessed version; the value could not be checked against real builds
  because no QEMU binary is available on the local host. It is marked
  provisional in code and must be confirmed on real QEMU builds.
- Process cleanup now kills the direct QEMU child and its job or process
  group. The fake helper test verifies that a spawned child dies after forced
  termination. Processes that escape the group or job, or a RustDroid hard
  kill, can still leave descendants behind.
- M3 has no production CLI command, as the plan allows. The fake QEMU helper is
  the test harness.

## 2. Files added or changed

Added:

- `crates/rustdroid-vm/Cargo.toml`
- `crates/rustdroid-vm/src/lib.rs`
- `crates/rustdroid-vm/tests/lifecycle.rs`
- `crates/rustdroid-qemu/Cargo.toml`
- `crates/rustdroid-qemu/src/lib.rs`
- `crates/rustdroid-qemu/src/error.rs`
- `crates/rustdroid-qemu/src/version.rs`
- `crates/rustdroid-qemu/src/args.rs`
- `crates/rustdroid-qemu/src/discovery.rs`
- `crates/rustdroid-qemu/src/qmp.rs`
- `crates/rustdroid-qemu/src/transport.rs`
- `crates/rustdroid-qemu/src/backend.rs`
- `crates/rustdroid-qemu/tests/qemu_backend.rs`
- `crates/rustdroid-qemu/tests/real_qemu.rs`
- `crates/rustdroid-qemu/tests/support/fake_qemu.rs`
- `docs/reports/M3_COMPLETION_REPORT.md`

Changed:

- `Cargo.toml`, `Cargo.lock`
- `docs/plans/M3_QEMU_INTEGRATION.md`, `docs/MILESTONES.md`,
  `docs/VIRTUALIZATION.md`, `docs/PLATFORM_SUPPORT.md`,
  `docs/KNOWN_LIMITATIONS.md`, `docs/CRATE_STRUCTURE.md`,
  `docs/ARCHITECTURE.md`, `docs/TESTING.md`, `docs/SECURITY.md`,
  `docs/LICENSING.md`, `docs/BUILDING.md`, `README.md`, `CHANGELOG.md`

## 3. Dependencies introduced

| Dependency | Pinned version | License | Minimum Rust | Used by |
| --- | --- | --- | --- | --- |
| `tokio` | 1.54.2 | MIT | 1.85 | `rustdroid-vm`, `rustdroid-qemu` (features `io-util`, `macros`, `net`, `process`, `rt-multi-thread`, `sync`, `time`) |
| `async-trait` | 0.1.92 | MIT OR Apache-2.0 | 1.71 | `rustdroid-vm`, `rustdroid-qemu` |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | 1.63 | now also a runtime dependency of `rustdroid-qemu` |

`serde`, `serde_json`, and `thiserror` were already pinned. Transitive licenses
and security advisories are not audited yet. `Cargo.lock` gained the Tokio
support crates (`bytes`, `mio`, `socket2`, `tokio-macros`,
`signal-hook-registry`, `wasi`).

## 4. Unsafe code

Both new crates use `#![forbid(unsafe_code)]`. The workspace lint stays
`unsafe_code = "deny"`. The FFI for process-tree cleanup lives only in
`rustdroid-platform`, in `process_tree_windows.rs` and
`process_tree_unix.rs`, each guarded by `#[allow(unsafe_code)]` with a review
note. Every unsafe block has a `SAFETY` comment, and the Windows handle is
moved across threads only through a reviewed `unsafe impl Send`. No new
unsafe code was added to `rustdroid-qemu` or `rustdroid-vm`.

## 5. Verification

Environment: Windows x64, Rust 1.100.1, `x86_64-pc-windows-gnu`, GNU
toolchain, 4 logical CPUs.

Commands run with `scripts/cargo.sh`:

```text
fmt --all --check
clippy --workspace --all-targets --all-features -- -D warnings
test --workspace --all-targets --all-features
build --workspace --release
```

All commands exited with status 0. The test run passed 72 tests:

| Suite | Passed | Failed | Notes |
| --- | ---: | ---: | --- |
| `rustdroid-cli` unit tests | 1 | 0 | |
| `rustdroid-cli` process tests | 7 | 0 | |
| `rustdroid-core` unit tests | 7 | 0 | |
| `rustdroid-core` integration tests | 14 | 0 | |
| `rustdroid-hypervisor` integration tests | 9 | 0 | |
| `rustdroid-platform` unit tests (Windows) | 2 | 0 | Process-tree attach validation |
| `rustdroid-platform` integration tests | 1 | 0 | |
| `rustdroid-vm` integration tests | 8 | 0 | Fake backend only |
| `rustdroid-qemu` unit tests | 11 | 0 | Version, args, QMP over in-memory streams |
| `rustdroid-qemu` backend tests | 12 | 0 | Fake QEMU helper binary, including child-process death |
| `rustdroid-qemu` real QEMU test | 1 | 0 | Printed `SKIPPED`; no QEMU binary on host. Not a real QEMU pass. |
| **Total** | **72** | **0** | |

The real QEMU test was run with `--nocapture`. It printed:

```text
SKIPPED: no usable QEMU binary: QEMU binary for x86_64 was not found; checked: ...
```

The local M2 capability result is still WHPX `Available`, so the skip is caused
by the missing QEMU binary. The fake QEMU helper tests do not prove QEMU
behavior, QMP details of a real QEMU build, accelerator proof queries, or
transport compatibility.

Linux KVM and macOS HVF code paths were not compiled or run locally. The Unix
domain socket transport and the Linux/macOS accelerator proof paths have no
test result on this host.

## 6. Hardware verification status

| Host | Backend | Result | Evidence or reason |
| --- | --- | --- | --- |
| Windows x64 | WHPX | **Blocked** | M2 capability is `Available`, but no QEMU binary is installed. Real QEMU start, accelerator proof, pause, resume, stop, forced crash, and cleanup were not run. |
| Windows ARM64 | WHPX | Blocked | No test host. |
| Linux x64 | KVM | Blocked | No test host; probe, Unix QMP transport, and KVM proof path not run. |
| Linux ARM64 | KVM | Blocked | No test host. |
| macOS Intel | HVF | Blocked | No test host. |
| macOS Apple Silicon | HVF | Blocked | No test host; HVF proof path and signing behavior with a real QEMU binary not run. |

No host has passed a real VM test. M3 is not hardware verified.

## 7. Known limitations

- **Real QEMU behavior is unverified**: QMP greeting and handshake details,
  `query-accelerators`, `query-accelerator`, and `query-kvm` response shapes,
  the Windows TCP loopback QMP endpoint, and Unix socket behavior are tested
  only against the fake helper and in-memory streams.
- **Minimum QEMU version is provisional** (`6.2.0`) and not checked against
  real builds. The plan requires confirming it on real QEMU builds.
- **Process-tree cleanup is scoped**: Windows Job Objects with kill-on-close
  and Unix process groups are implemented and tested with the fake helper. A
  process that escapes its group or job, or a RustDroid hard kill, can still
  leave descendants behind.
- **No automatic supervision task**: unexpected exit is detected when
  `status()` or `stop()` runs, not by a background watcher. The controller does
  not push crash notifications to callers. QMP events are recorded while
  waiting for command responses, not read continuously between commands.
- **QMP events are diagnostics only**: `SHUTDOWN`, `STOP`, `RESUME`, guest
  panic, and I/O error events are kept in history but do not drive lifecycle
  changes yet.
- **Stop uses QMP `quit` only**: there is no guest ACPI shutdown in M3.
- **Runtime directory cleanup depends on the process**: `tempfile` removes the
  directory on stop or failure. A hard kill of the RustDroid process leaves the
  directory behind.
- **No production CLI command**: M3 exposes a library API and tests only.
- **No Windows Unix-socket experiment result**: the plan asked to test whether
  the target QEMU build supports a Unix socket on Windows. The implementation
  uses loopback TCP on Windows without testing a real build.
- **Builds and tests ran only on Windows x64 GNU locally**: Linux and macOS
  compilation is not confirmed; the GitHub Actions workflow has not run.

## 8. Exit criteria status

| Criterion | Status |
| --- | --- |
| 1. Builds, format, Clippy, tests pass on Linux, Windows, macOS CI; run recorded | Partially met: all checks pass locally on Windows x64. Linux, macOS, and remote CI not run. |
| 2. Fake-server and helper-process tests cover protocol, timeout, cleanup, crash deterministically | Met with the local fake helper and in-memory QMP streams. |
| 3. Real QEMU starts with the native accelerator on at least one hardware host, confirms state and accelerator, pauses, resumes, stops, reports forced crash as `Failed` | **Blocked**: no QEMU binary on the local host. No hardware run recorded. |
| 4. Unavailable accelerator or unsupported guest architecture never falls back to software emulation or reports `Running` | Met by code and tests: start refuses before launch; arguments always carry the native accelerator and reject `tcg`; QMP must prove the accelerator. Real QEMU rejection behavior not tested. |
| 5. QMP is reachable only on a private local endpoint; no shell; logs and transcripts bounded | Met by code and tests for the local endpoint and argument list (no shell). Unix socket permissions and a real QEMU connection not tested. |
| 6. Hardware results recorded per host; untested hosts blocked in `PLATFORM_SUPPORT.md` | Met: all hosts are listed as blocked for M3 hardware verification. |
| 7. Documentation updated | Met: virtualization, platform support, limitations, crate structure, milestones, and this report; other docs updated as well. |

M3 implementation is complete at the library and fake-backend level. The
hardware verification criterion is blocked and remains open.

## 9. Next milestone

M4: Android image metadata, import, checksum verification, architecture
compatibility, and device profiles. Before M3 can be marked hardware verified, a
host with a real QEMU binary must run the gated test on Windows WHPX, Linux KVM,
and macOS HVF, and the results must be recorded here.
