# M3 Implementation Plan: QEMU Integration

Status: implemented and locally tested with a fake QEMU helper on Windows x64;
hardware verification is blocked because no QEMU binary is installed on the
local host. See [M3_COMPLETION_REPORT.md](../reports/M3_COMPLETION_REPORT.md).
The plan text below is kept as written.

## Goal

Supervise a real QEMU process through QMP with native hardware acceleration.
Support start, stop, pause, resume, status confirmation, and crash detection.
Fail clearly when QEMU, the accelerator, or the guest architecture is not
usable. Never fall back to software CPU emulation.

## Prerequisites

- M1 shared types, logging, errors, and VM state rules.
- M2 compatibility report with an `Available` hardware backend and verified
  guest architecture rules.
- A real QEMU installation for each test host and access to real hardware
  virtualization.

## Scope

In scope:

- QEMU binary discovery and version verification.
- Typed launch configuration and argument construction without a shell.
- Process supervision, bounded stderr capture, timeout handling, and cleanup.
- QMP transport, handshake, request/response correlation, events, and timeouts.
- A `rustdroid-vm` controller and backend trait.
- A `rustdroid-qemu` backend with start, stop, pause, resume, and status
  confirmation.
- Crash detection and error reports.
- Integration tests with a fake backend for deterministic failure cases, plus
  real QEMU tests on hardware.

Out of scope:

- Android kernel, system image, and boot. Those are M4/M5.
- Graphics, input, ADB, networking, and audio. Those are M6-M8.
- Desktop UI and daemon packaging. The library API and tests are the M3
  deliverable.

## Crates and boundaries

- **`rustdroid-vm`** owns typed VM launch data, a backend abstraction, the
  lifecycle controller, and state serialization. It depends on `rustdroid-core`
  and must not depend on `rustdroid-qemu`.
- **`rustdroid-qemu`** implements the backend trait. It owns QEMU discovery,
  version parsing, typed arguments, the QMP client, and process supervision.
  It depends on `rustdroid-core`, `rustdroid-platform`,
  `rustdroid-hypervisor`, and the backend trait from `rustdroid-vm`.
- **`rustdroid-platform`** gains only the process and local socket helpers that
  need OS-specific code. General async process and socket code stays in the
  backend crate where possible.

An application or future daemon composes the controller with the QEMU backend.
The VM crate does not import QEMU types.

## QEMU discovery and version checks

1. Accept an explicit path from typed configuration. Validate that it is a
   file, not a directory, and executable for the current user.
2. Otherwise search `PATH` for the architecture-specific system binary:
   `qemu-system-x86_64` or `qemu-system-aarch64`, with `.exe` on Windows.
3. Run the selected binary with `--version` directly, without a shell, with a
   short timeout and bounded output. Record the resolved path, file identity if
   available, and parsed version.
4. Parse the version robustly. The first line normally has the form
   `QEMU emulator version X.Y.Z`, but distribution suffixes must be handled.
   Reject unparsable output with the raw first line in the error.
5. Define the minimum supported QEMU version in M3 after checking QMP features
   and accelerator flags on real builds. Do not use a guessed version.
6. A missing binary, wrong architecture binary, unsupported version, or
   unreadable executable is a distinct error. There is no automatic download or
   substitute emulator.

## Accelerator and architecture enforcement

- The launch request must carry the M2 backend result and the guest
  architecture. Start fails before process launch if capability is not
  `Available` or the architecture is unsupported.
- The command builder always passes the native accelerator explicitly:
  `whpx`, `kvm`, or `hvf`. It must never accept `tcg` or an empty accelerator
  for a real VM start.
- After QEMU starts and QMP is ready, verify the active accelerator using an
  authoritative QEMU query available in the supported version. Evaluate
  `query-accel`, `query-kvm`, and machine QOM properties during M3, and record
  which one is used on each backend. A command-line flag alone is not proof.
- If QEMU rejects the accelerator, exits, or cannot prove native acceleration,
  terminate it and report failure. Do not retry without acceleration.

## QMP transport and client

- On Linux and macOS, use a QEMU QMP server on a Unix domain socket in the
  private per-launch runtime directory, with user-only permissions where the
  platform supports them. Verify QEMU's socket behavior on both hosts.
- On Windows, test whether the target QEMU build supports a Unix socket QMP
  endpoint. If it does not, use a loopback TCP endpoint on `127.0.0.1` with an
  ephemeral port allocated safely for the launch. Never bind to a non-loopback
  address. Record which transport was verified.
- QMP is newline-delimited JSON. The client must:
  - read the greeting and send `qmp_capabilities`;
  - correlate command responses with request IDs;
  - route asynchronous events separately from responses;
  - handle QMP error objects with class and description;
  - reject malformed JSON, oversized messages, wrong response IDs, and
    responses after a timeout;
  - apply bounded timeouts to connect, handshake, commands, and shutdown;
  - close cleanly and report EOF as a backend failure unless stop was requested.
- Limit message size (initial proposal: 1 MiB per message, lowered if QEMU
  responses allow). Do not grow buffers without bound.

## Lifecycle design

1. **Start**
   - Validate configuration and runtime paths.
   - Run QEMU discovery and the native acceleration checks.
   - Create a private per-launch runtime directory and QMP endpoint.
   - Start QEMU with explicit arguments, the required accelerator, and paused
     CPUs so the controller can connect before the guest runs.
   - Connect QMP, complete the handshake, verify the accelerator, send `cont`,
     and confirm the state with `query-status`.
   - Move `Starting` to `Running` only after confirmation. A failure releases
     the process and runtime files and ends in `Failed`.
2. **Pause and resume**
   - Pause with QMP `stop`, verify `query-status`, then mark `Paused`.
   - Resume with `cont`, verify `query-status`, then mark `Running`.
   - Reject pause or resume in states where the transition is not allowed.
3. **Stop**
   - M3 has no guest operating system in the minimal test machine. Stop is an
     explicit backend shutdown: request QMP `quit`, wait for process exit, and
     escalate to process termination after a bounded timeout.
   - Move to `Stopping` when the request begins. Move to `Stopped` only after
     QEMU exits. Timeout and forced termination end in `Failed` with details.
   - Later milestones add guest ACPI shutdown and a guest-visible stop flow.
4. **Crash and event handling**
   - Supervise the child process and the QMP connection together.
   - Handle `SHUTDOWN`, `STOP`, `RESUME`, guest panic, and I/O error events.
     Map events into lifecycle actions or diagnostics; do not mark a normal
     event as a crash.
   - Unexpected exit or QMP loss outside a stop request moves a running or
     paused VM to `Failed` and records the exit status, signal if available,
     QMP event history, and the tail of QEMU stderr.
   - A requested stop that ends in exit is `Stopped`, not `Failed`.
5. **Serialization and cleanup**
   - Serialize state changes through one controller task. State queries must
     not race a transition.
   - Release QMP endpoints, runtime directories, and process resources on all
     paths. On Unix, evaluate process groups; on Windows, evaluate a Job Object
     with kill-on-close so helper processes do not survive QEMU. Add the chosen
     mechanism to `rustdroid-platform` with FFI review.
   - Never report a running state from child process existence alone.

## Error model

Expected error cases with their required handling:

| Error | Handling |
| --- | --- |
| QEMU binary missing or not executable | Fail before launch with search locations and the checked path. |
| QEMU version unparsable or too old | Fail before launch with the raw version line and required minimum. |
| Accelerator unavailable or rejected | Fail before or immediately after launch; no software fallback; include M2 evidence and QEMU stderr. |
| QMP endpoint cannot be created | Clean up runtime files; fail with the path and OS error. |
| QMP greeting, handshake, or command timeout | Terminate the launched process, clean up, end in `Failed`, include transcript tail without secrets. |
| Malformed QMP message or mismatched response ID | Treat as backend protocol failure; terminate and clean up. |
| Unexpected QEMU exit | Move to `Failed` and record exit details. |
| Stop timeout | Force termination only after timeout; record that forced termination occurred; end in `Failed` if QEMU did not exit normally. |
| Invalid state request, such as resume while created | Return the core transition error; leave state unchanged. |

Errors must separate a short user message from developer detail. QMP transcripts
and stderr tails are bounded.

## Implementation steps

1. Define the VM backend interface and controller in `rustdroid-vm`; reuse
   `VmId`, `VmState`, and `CoreError`. Use a small serialized actor/task for
   state changes. Decide between native async trait methods and a boxed future
   or `async-trait` based on object-safety needs.
2. Add QEMU discovery, version probing, and typed argument construction in
   `rustdroid-qemu`, with unit tests for every argument rule and rejection of
   unaccelerated launch.
3. Implement the QMP codec and client with injectable async streams. Test
   against a fake QMP server first.
4. Add QMP transport creation and process supervision. Integrate process exit
   with the controller as one event loop.
5. Add cleanup, timeout, stderr tail capture, and crash reporting.
6. Add a minimal QEMU backend test that launches a paused machine with no disk
   and no Android image, confirms native acceleration, resumes, pauses, resumes,
   and stops.
7. Run the real hardware test matrix and record the exact QEMU versions, host
   details, accelerator query used, and results.
8. Update documentation and write the M3 completion report.

## Dependencies to evaluate

Pin versions when added. Candidates:

- `tokio` with process, net, io-util, sync, time, macros, and runtime features.
- `serde` and `serde_json` for QMP and typed launch configuration.
- `thiserror` for backend error types; `anyhow` stays at application edges.
- `async-trait` only if the backend abstraction needs object-safe async methods.
- `tempfile` as a dev dependency for runtime directories and tests.

Avoid a full async runtime in `rustdroid-core`. Tokio belongs in the VM and
QEMU crates.

## Test plan

1. **Unit tests**: version parsing across real sample strings, argument
   construction, no-software-fallback assertion, QMP framing, response ID
   correlation, interleaved events, QMP errors, malformed and oversized input,
   and timeout mapping.
2. **Fake backend tests**: a small test helper process that exits normally,
   exits unexpectedly, ignores stop, or never opens QMP. These tests exercise
   supervision and cleanup but do not prove QEMU behavior.
3. **QMP integration tests**: fake QMP server over the real local transport,
   covering greeting, handshake, `query-status`, `stop`, `cont`, `quit`, event
   injection, EOF, and stalled responses.
4. **Real QEMU tests**: gated on a detected QEMU binary and M2 `Available`
   result. On Linux CI runners without KVM or macOS runners without HVF, mark
   tests skipped with the capability reason. Record passing hardware runs in
   the milestone report.
5. **Crash tests**: terminate QEMU from outside during a run, verify `Failed`,
   exit details, cleanup, and that a later start can create a fresh runtime
   directory.
6. **CLI or test-harness demonstration**: use the real library interface, not
   direct QMP shell commands, to show the lifecycle. M3 does not need a
   production CLI command, but a small test harness may expose it.

Real-hardware matrix for completion:

| Host | Backend | Minimum real check |
| --- | --- | --- |
| Windows x64 | WHPX | Start paused, verify active accelerator, resume, pause, resume, stop, forced crash, cleanup. |
| Linux x64 | KVM | Same checks with `/dev/kvm`. |
| macOS Apple Silicon | HVF | Same checks, including signing/entitlement behavior of the actual QEMU binary. |
| macOS Intel | HVF | Same checks if hardware is available. |
| Windows ARM64 / Linux ARM64 | WHPX / KVM | Run when hardware is available; otherwise report blocked, not passed. |

## Exit criteria

1. All crates build, format, pass Clippy with warnings denied, and pass tests on
   Linux, Windows, and macOS CI; the run is recorded.
2. Fake-server and helper-process tests cover protocol, timeout, cleanup, and
   crash cases deterministically.
3. Real QEMU starts with the native accelerator on at least one hardware host,
   confirms its state through QMP and an accelerator query, pauses, resumes,
   stops, and reports a forced crash as `Failed`.
4. An unavailable accelerator or unsupported guest architecture never launches a
   software-emulated fallback and never reports `Running`.
5. QMP is reachable only on a private local endpoint. No shell is used to start
   QEMU. Logs and transcripts are bounded.
6. Hardware results are recorded per host. Untested hosts are blocked and listed
   in `PLATFORM_SUPPORT.md`.
7. Documentation updates: `VIRTUALIZATION.md`, `PLATFORM_SUPPORT.md`,
   `KNOWN_LIMITATIONS.md`, `CRATE_STRUCTURE.md` if boundaries change,
   `MILESTONES.md`, and the M3 completion report.

## Risks and open questions

- Windows QMP transport support depends on the QEMU build. This is the first
  experiment in M3.
- The QMP command that proves the active accelerator may differ by QEMU
  version. Verify it with real binaries and document the evidence.
- QEMU child cleanup may need Job Objects on Windows and process groups or
  subreapers on Unix. A direct child kill alone may leave helpers.
- The backend trait must stay usable from a future daemon without tying the UI
  to QEMU types.
- QEMU behavior on macOS with code signing and the hypervisor entitlement must
  be tested with the exact binary RustDroid will launch.

## Next milestone after M3

M4 starts Android image metadata, import, checksum verification, architecture
compatibility, and device profiles. M5 then boots a real image through the
verified VM backend.
