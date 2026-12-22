# Architecture

Status: M5 Android boot groundwork. This document describes the rules for the
full product and clearly marks which parts exist today.

## Goals and hard constraints

1. Performance, stability, application compatibility, cross-platform support,
   maintainability, and user experience, in that order.
2. Hardware virtualization only: WHPX on Windows, KVM on Linux, and
   Hypervisor.framework on macOS. RustDroid never falls back to software CPU
   emulation.
3. QEMU is an external, supervised process. RustDroid controls it through QMP
   and a typed command line. RustDroid does not implement a hypervisor or a CPU
   emulator.
4. Host user-interface rendering and Android guest graphics acceleration are
   separate systems.
5. All virtualization features sit behind platform-independent Rust traits.
6. Operating-system-specific code is isolated. Unsafe code is denied by default
   and must be local, documented, and reviewed.

## Layers

The planned dependency direction is from top to bottom. A crate may depend only
on crates in its own layer or lower layers, and only where the dependency table
in [CRATE_STRUCTURE.md](CRATE_STRUCTURE.md) allows it.

| Layer | Crates | Responsibility |
| --- | --- | --- |
| Applications | `apps/desktop`, `apps/cli`, `apps/daemon` | User interface, command-line commands, long-running service and IPC server. |
| Orchestration | `rustdroid-vm`, `rustdroid-android`, `rustdroid-device`, `rustdroid-settings`, `rustdroid-monitor` | VM lifecycle, Android image rules, device profiles, user settings, metrics. |
| Capabilities | `rustdroid-qemu`, `rustdroid-graphics`, `rustdroid-input`, `rustdroid-audio`, `rustdroid-network`, `rustdroid-storage`, `rustdroid-adb`, `rustdroid-ipc`, `rustdroid-plugin` | Backend integration and reusable services. |
| Host abstraction | `rustdroid-hypervisor`, `rustdroid-platform` | Hardware virtualization policy and the only crate that uses host OS APIs and FFI. |
| Foundation | `rustdroid-core` | Shared value types, errors, configuration, logging, diagnostics. Depends on no RustDroid crate. |

M1 added `rustdroid-core` and `apps/cli`. M2 added `rustdroid-platform` and
`rustdroid-hypervisor`. M3 adds `rustdroid-vm` and `rustdroid-qemu`. Empty
crates are not created to make the tree look complete. Each crate is created
when its milestone starts.

## Dependency rules

1. `rustdroid-core` is a leaf. It uses only general-purpose libraries. It does
   not depend on QEMU, Android, egui, wgpu, Tokio runtimes, or OS FFI.
2. `rustdroid-platform` owns host OS detection, permission checks, path rules,
   and low-level socket and process helpers. OS-specific code does not spread
   into UI, Android, or orchestration crates.
3. `rustdroid-hypervisor` owns the platform-independent virtualization policy
   and capability model. It may depend on `rustdroid-core` and
   `rustdroid-platform`. It must never provide a software-emulation fallback.
4. `rustdroid-qemu` owns QEMU discovery, version checks, command construction,
   process supervision, and the QMP client. It does not manage Android images
   or device profiles. It receives typed launch data from the VM layer.
5. `rustdroid-vm` owns VM configuration and lifecycle coordination. Backend
   behavior is expressed as traits. `rustdroid-vm` does not depend on
   `rustdroid-qemu`; an application or service composes the VM controller with
   the QEMU backend. This prevents a dependency cycle.
6. Android image rules live in `rustdroid-android`. Storage mechanics live in
   `rustdroid-storage`. Neither crate controls a QEMU process.
7. Host UI code stays in `apps/desktop`. Guest graphics code stays in
   `rustdroid-graphics`. UI crates and `wgpu` do not become dependencies of the
   daemon, CLI, or guest graphics crate.
8. IPC message types live in one place, `rustdroid-ipc`. The daemon, desktop
   app, and CLI share those types. They do not depend on each other's internal
   modules.
9. `apps/*` crates contain composition and presentation only. Domain rules
   belong in library crates so that they can be tested without a UI.
10. The dependency graph must stay acyclic. CI will gain an explicit boundary
    check when more crates exist.

## M1 and M2 implementation

`rustdroid-core` provides:

- Types in `types.rs`: host OS, CPU architecture, host platform, required
  virtualization backend and QEMU accelerator name, Android version 10 through
  16 with API level, validated `VmId`, and the `VmState` lifecycle state machine.
- Errors in `error.rs` and `config.rs`: typed messages with invalid values,
  file paths, line and column details, and wrapped OS errors.
- Configuration in `config.rs`: strict TOML with unknown fields rejected, a
  1 MiB input limit, defaults, and validation of log file paths.
- Logging in `logging.rs`: process-wide `tracing` subscriber, level and format
  settings, standard-error or append-only file output, and a guard that flushes
  file records at shutdown.
- Diagnostics in `diagnostics.rs`: host OS and architecture, build profile,
  CPU count, and the required backend. The report says that availability is
  not probed.

`rustdroid-platform` is the only crate with OS FFI. It probes WHPX on Windows,
KVM on Linux, and Hypervisor.framework on macOS, and returns plain
`ProbeOutcome` data with checks and evidence. It does not print or decide user
messages.

`rustdroid-hypervisor` turns a probe into a `CompatibilityReport`, owns the
capability states, guest architecture rules, and remediation text, and never
offers software CPU emulation. Only `CapabilityState::Available` permits a
future VM start.

`apps/cli` provides `rustdroid diagnostics [--json]` and
`rustdroid doctor [--json]`. Both are real process-level interfaces and are
tested as child processes.

## M3 implementation

`rustdroid-vm` owns the `VmBackend` trait and `VmController`. The controller is
one serialized actor task; every state change uses `VmState::transition`.
Start checks the M2 capability state and guest architecture before calling the
backend. `rustdroid-vm` does not depend on QEMU.

`rustdroid-qemu` implements `VmBackend`. It discovers QEMU, builds arguments
without a shell, starts QEMU paused, connects QMP, proves the native
accelerator through a query chain, sends `cont`, and confirms `query-status`.
It handles pause, resume, stop with forced termination after a timeout, and
crash reporting with exit code and a bounded stderr tail. It depends on
`rustdroid-platform` for process-tree ownership; Tokio covers sockets and
process spawning.

M3 does not yet include an Android image, guest shutdown, or a background
supervision task. Process-tree cleanup is implemented for the direct QEMU job
or process group.

## Virtual machine start flow

The following flow is the design target. Steps 1 to 7 are implemented: M4 adds
image and storage resolution, and M5 adds disk boot with a kernel, ramdisk, and
virtio drives. The flow is tested with a fake QEMU helper and with real QEMU.
QEMU 11.2.0 under WHPX passed the x86_64 real-QEMU tests on Windows x64; the
Linux, macOS, and aarch64 paths are unverified. Guest shutdown and a completed
Android boot remain open.

1. Validate the typed VM configuration and resolve the Android image and
   storage.
2. Ask the platform layer for virtualization capability and permission state.
   Stop with an actionable error if the required backend is not available.
3. Verify the guest architecture against the host and backend. Stop if QEMU
   would need software CPU emulation.
4. Verify the QEMU binary and version. Build explicit arguments without a shell.
5. Create a private runtime directory and management endpoint. Start QEMU with
   the required hardware accelerator flag and a QMP endpoint.
6. Connect to QMP, perform the capabilities handshake, and query the actual VM
   status. Move to `Running` only after the backend confirms it.
7. Supervise process exit and QMP events. A crash moves the VM to `Failed` and
   records the exit code and recent stderr. A normal stop moves it to `Stopped`.
8. Release sockets, locks, and runtime files. Never report `Running` from process
   existence alone.

## Architecture decisions

| ID | Decision | Status | Reason and consequence |
| --- | --- | --- | --- |
| ADR-001 | Use QEMU as an external supervised process controlled through QMP. | Accepted | Keeps CPU virtualization and device emulation out of RustDroid. Adds process, socket, and protocol failure handling. |
| ADR-002 | Hardware virtualization is mandatory. | Accepted | Meets the performance objective. Unsupported hosts fail with an explanation instead of using slow software emulation. |
| ADR-003 | Create crates only when a milestone needs them. | Accepted | Avoids empty placeholders and false impressions of completeness. The crate plan is documentation, not a promise of compiled code. |
| ADR-004 | Configuration rejects unknown fields. | Accepted | Catches typos and unsupported options early. New options require a deliberate config schema change. |
| ADR-005 | Logging is configured by typed settings, not `RUST_LOG`. | Accepted | The same settings behave the same in the CLI, daemon, and desktop app. Unexpected environment variables cannot change diagnostics silently. |
| ADR-006 | Build and test on all three hosts in CI; hardware checks need real hosts. | Accepted | Compilation is not proof of virtualization support. Platform-specific capability results must record whether they were verified on hardware. |

## Failure boundaries

- Configuration errors never start a process.
- Logging initialization failure stops startup and reports the path and cause.
- A state transition error leaves the stored state unchanged.
- QEMU start failure, QMP failure, and unexpected exit are separate error cases
  in M3. Each must include diagnostic detail for developers and a short message
  for users.
- Missing or disabled virtualization, unsupported architecture, insufficient
  memory, invalid images, and corrupt disks are explicit errors. None are
  silently repaired or ignored.
