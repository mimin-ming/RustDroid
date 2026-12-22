# Security

Status: M3 QEMU integration. This page lists what is implemented and what is
still missing. It is not a claim that the product is ready for untrusted
guests or untrusted users.

## M3 controls

- **No shell for QEMU**: the backend starts QEMU directly with an argument list.
  The accelerator must be `whpx`, `kvm`, or `hvf`; `tcg` and empty values are
  rejected before launch.
- **Fail-closed accelerator proof**: start does not report `Running` until QMP
  confirms the state and proves the native accelerator. No software fallback
  exists. Refused starts terminate the launched process and remove the runtime
  directory.
- **Private local QMP endpoint**: Unix uses a socket in a private per-launch
  `tempfile` directory. Windows binds loopback TCP `127.0.0.1` with an ephemeral
  port and never binds a non-loopback address. The endpoint is removed on stop
  and failure paths.
- **Bounded inputs**: QMP messages are limited to 1 MiB, the event history to
  64 entries, and the QEMU stderr tail to 8 KiB. Malformed messages, wrong or
  missing response IDs, and oversized messages are rejected.
- **Bounded timeouts**: discovery, connect, handshake, commands, and shutdown
  have explicit timeouts. Stop escalates to process termination only after the
  shutdown timeout and records that forced termination occurred.
- **No unsafe code added**: `rustdroid-vm` and `rustdroid-qemu` use
  `#![forbid(unsafe_code)]`.

The QMP endpoint design and accelerator proof are tested only with a fake QEMU
helper and in-memory streams. Real QEMU behavior and Unix socket permissions
are not verified yet.

## M2 controls

- **Narrow FFI scope**: `rustdroid-platform` is the only crate with OS FFI. Each
  platform module has one narrow `allow(unsafe_code)` attribute. Every unsafe
  block has a `SAFETY:` comment that states the invariant.
- **Read-only probes**: `doctor` does not change host settings. Windows loads
  `WinHvPlatform.dll` dynamically, calls `WHvGetCapability` for
  `HypervisorPresent`, and frees the module. Linux opens `/dev/kvm` read/write
  with a close-on-exec descriptor and calls `KVM_GET_API_VERSION`. macOS calls
  `hv_vm_create` with a null configuration and immediately `hv_vm_destroy`; it
  creates no vCPU and no guest memory.
- **Explicit capability states**: only `available` permits a future VM start.
  Unknown and error results never become success, and software CPU emulation is
  never offered as a fallback.
- **No shell execution**: probes call OS APIs directly. No subprocess is
  started.

## M1 controls

- **No unsafe code in current crates**: the workspace denies `unsafe_code`, and
  `rustdroid-core` uses `#![forbid(unsafe_code)]`. Future FFI must be scoped and
  documented; no blanket exception is allowed.
- **Validated VM identifiers**: `VmId` accepts only 1 to 63 ASCII letters,
  digits, hyphens, or underscores, must start with a letter or digit, and
  rejects Windows device names. This blocks path traversal and reserved file
  names before an identifier can become a path.
- **Strict configuration**: unknown TOML fields are rejected, defaults are
  typed, log file paths are validated, and input is limited to 1 MiB. Errors
  include the file path and TOML line and column.
- **Bounded shared types**: Android versions are limited to 10 through 16 and
  VM transitions follow an explicit table.
- **No shell execution**: current code starts no external commands. Future QEMU
  and ADB calls must use argument lists without a shell.
- **Process-level CLI tests**: the command-line binary is tested as a real child
  process, including invalid input and JSON output.

## Relevant limits of current controls

- Logging does not redact secrets. Callers must not log keys, tokens, or private
  data. No secret storage exists yet.
- `diagnostics` collects host metadata only. `doctor` probes hardware
  virtualization but does not inspect code-signing entitlements on macOS.
- The macOS probe creates and destroys an empty VM in the checking process as
  an access check. M3 must confirm this remains safe with the signed QEMU
  process and the packaged application.
- `scripts/cargo.sh` changes `PATH` for build commands only. It is not a runtime
  helper.
- **Process-tree cleanup is scoped**: Windows Job Objects with kill-on-close
  and Unix process groups are implemented in `rustdroid-platform`. Processes that
  escape their group or job, and RustDroid hard kills, can still leave
  descendants or runtime files behind.
- **Runtime files after a hard crash**: the runtime directory is removed on stop
  and failure paths, but a hard kill of the RustDroid process leaves it behind.
  No stale-directory cleanup exists yet.
- **QMP events and stderr are not redacted**: the bounded stderr tail and event
  names go into error detail strings. Callers must not put secrets in QEMU
  arguments.
- Cargo dependencies are pinned exactly and recorded in `Cargo.lock`. A formal
  advisory and license audit is planned for M15.

## Planned controls by milestone

| Area | Planned control | Milestone |
| --- | --- | --- |
| Host detection | Report firmware virtualization disabled, missing WHPX/KVM/HVF, and permission denied separately with remediation. | M2 (implemented; Linux and macOS hosts not yet verified) |
| QEMU launch | Argument lists only, private runtime directory, restricted QMP endpoint, no public management port. | M3 (implemented; local endpoint, no shell, bounded output; Windows Job Objects and Unix process groups kill descendants on forced termination; real QEMU and Unix socket permissions not yet verified) |
| Images | Validate archive paths, entry types, sizes, and checksums before import. Treat images as untrusted data. | M4 |
| Android boot | Read-only base images, single-writer disk locks, no automatic repair. | M5 |
| Input | Release held keys and touches on focus loss; validate event ranges. | M7 |
| ADB and network | Loopback-only ADB by default, explicit opt-in for non-loopback binds, secret-free logs. | M8 |
| Desktop and daemon | Least-privilege process operation, restricted IPC socket permissions, typed versioned IPC messages. | M10 |
| Release | Dependency advisory audit, license audit, installer and update signing. | M14-M15 |

## Threat model notes

- Android images, APK files, archive contents, and guest output are untrusted.
- QEMU is a separate native process and a large attack surface. Keep it
  supervised, apply timeouts, and keep its management endpoint local.
- A compromised guest must not gain arbitrary host file access through shared
  folders, clipboard, or path translation. Those features need explicit sharing
  roots and validation.
- Multiple VMs must not share writable disks or management sockets.

## Reporting

Report suspected vulnerabilities privately to the project maintainers. Do not
open a public issue with exploit details before maintainers have had time to
respond. No public security contact is recorded yet; this must be added before
a public release.

## Not implemented yet

There is no continuous supervision task, image verification, checksum
validation, ADB binding policy, Unix socket permission check, privilege drop,
sandboxing, update signing, or dependency advisory gate yet. Process-tree
cleanup is implemented for the direct QEMU job or process group. These are
tracked in the table above.
