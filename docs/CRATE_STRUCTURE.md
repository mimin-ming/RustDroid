# Crate Structure

This document defines crate boundaries. A crate listed as planned does not
exist yet. M1 created `rustdroid-core` and `apps/cli`; M2 added
`rustdroid-platform` and `rustdroid-hypervisor`; M3 adds `rustdroid-vm` and `rustdroid-qemu`. M4 adds `rustdroid-storage`, `rustdroid-android`, and `rustdroid-device`.

## Implemented packages

| Package | Path | Milestone | Responsibility | Allowed RustDroid dependencies |
| --- | --- | --- | --- | --- |
| `rustdroid-core` | `crates/rustdroid-core` | M1 | Shared value types, errors, validated configuration, logging setup, diagnostics. | None. It is the leaf crate. |
| `rustdroid-platform` | `crates/rustdroid-platform` | M2 | Read-only WHPX, KVM, and Hypervisor.framework probes and OS error mapping. The only crate with OS FFI. | None today. It returns plain probe data and does not depend on a RustDroid crate. |
| `rustdroid-hypervisor` | `crates/rustdroid-hypervisor` | M2-M3 | Capability states, compatibility report, guest architecture rules, remediation text. | `rustdroid-core`, `rustdroid-platform` |
| `rustdroid-vm` | `crates/rustdroid-vm` | M3, M5 | Typed launch data, backend trait, serialized lifecycle controller, runtime state reconciliation, and M5 console boot detection (`boot` module). Does not depend on QEMU. | `rustdroid-core`, `rustdroid-hypervisor` |
| `rustdroid-qemu` | `crates/rustdroid-qemu` | M3 | QEMU discovery and version checks, typed command-line construction, process supervision, QMP client and transport, QEMU backend. | `rustdroid-core`, `rustdroid-hypervisor`, `rustdroid-vm` |
| `rustdroid-storage` | `crates/rustdroid-storage` | M4-M5 | Managed storage roots, path safety, atomic publishing, SHA-256 integrity, free-space checks, exclusive locking, and qcow2 overlays. | `rustdroid-core`, `rustdroid-platform` |
| `rustdroid-android` | `crates/rustdroid-android` | M4 | Android image metadata, manifests, import, checksum verification, and host compatibility. | `rustdroid-core`, `rustdroid-storage` |
| `rustdroid-device` | `crates/rustdroid-device` | M4 | Device profiles, display settings, and image/profile compatibility. | `rustdroid-core` |
| `rustdroid-cli` (`rustdroid` binary) | `apps/cli` | M1, M2, M4, M5 | Command-line entry point. Exposes `diagnostics`, `doctor`, `images import`, `images list`, `devices list`, and `boot` (`rustdroid boot`), plus the M5 boot configuration mapping in its library target. | `rustdroid-core`, `rustdroid-hypervisor`, `rustdroid-qemu`, `rustdroid-storage`, `rustdroid-android`, `rustdroid-device`; later `rustdroid-ipc` and client-facing types. |

`rustdroid-core` dependencies are general-purpose libraries only: `serde`,
`thiserror`, `toml`, `tracing`, `tracing-appender`, and `tracing-subscriber`.
`rustdroid-platform` uses `windows-sys` on Windows and `libc` on Linux and
macOS. `rustdroid-hypervisor` adds `serde` and `thiserror`. `rustdroid-android` adds
`zip` (with `deflate` only) and `tempfile`. The CLI adds `anyhow`, `clap`,
`serde_json`, `rustdroid-hypervisor`, `rustdroid-storage`, `rustdroid-android`,
and `rustdroid-device` (with `rustdroid-platform`, `tempfile`, and `zip` as
dev-dependencies for tests). `rustdroid-vm` adds
`tokio`, `async-trait`, `serde`, and `thiserror`. `rustdroid-qemu` adds `tokio`,
`async-trait`, `serde`, `serde_json`, `thiserror`, and `tempfile`.

M5 dependency notes:

- `rustdroid-storage` now depends on `rustdroid-platform` for free-space and
  locking helpers.
- `rustdroid-qemu` keeps `DisplayMode`, `DriveSpec`, `DriveFormat`, and
  `QemuLaunchSpec` in its own crate and does not depend on `rustdroid-device`.
- `rustdroid-vm` keeps boot detection in `rustdroid-vm::boot` and does not
  carry boot image paths or device profiles.

M3 dependency deviations from the original plan:

- `rustdroid-qemu` now depends on `rustdroid-platform` for process-tree
  ownership. It still does not need the platform crate for discovery, version
  probing, QMP, or sockets: Tokio covers process spawning and sockets, and the
  QMP endpoint choice is a small inline branch.
- `rustdroid-vm` depends on `rustdroid-hypervisor` in addition to
  `rustdroid-core`, so the controller can check capability and guest
  architecture before calling the backend.
- `rustdroid-qemu` includes a `rustdroid-fake-qemu` binary target built from
  `tests/support/fake_qemu.rs`. It is a test harness, not a product binary.

## Planned packages

| Package | Path | Milestone | Responsibility | Allowed RustDroid dependencies | Must not depend on |
| --- | --- | --- | --- | --- | --- |
| `rustdroid-graphics` | `crates/rustdroid-graphics` | M6 | Guest GPU and display transport, rendering backend selection, frame pacing, FPS limits, resolution scaling. | `rustdroid-core`, `rustdroid-platform` | egui/eframe and desktop UI code |
| `rustdroid-input` | `crates/rustdroid-input` | M7 | Keyboard, mouse, touchscreen, multi-touch, and gamepad event mapping. | `rustdroid-core` | UI crates |
| `rustdroid-audio` | `crates/rustdroid-audio` | M8 | Guest audio routing and host audio devices. | `rustdroid-core`, `rustdroid-platform` | UI crates |
| `rustdroid-network` | `crates/rustdroid-network` | M8 | User-mode networking, loopback management, explicit port forwarding, ADB binding policy. | `rustdroid-core`, `rustdroid-platform` | UI crates |
| `rustdroid-adb` | `crates/rustdroid-adb` | M8 | ADB client, APK installation, file transfer, and clipboard transport. | `rustdroid-core`, `rustdroid-network` | UI crates |
| `rustdroid-ipc` | `crates/rustdroid-ipc` | M3 or M10 | Typed daemon/client messages and versioned protocol definitions. | `rustdroid-core` | Transport-specific UI code |
| `rustdroid-monitor` | `crates/rustdroid-monitor` | M10, M12 | Metrics collection, performance history, and profiling probes. | `rustdroid-core` | UI crates |
| `rustdroid-settings` | `crates/rustdroid-settings` | M10, M11 | User settings, profile persistence, import and export. | `rustdroid-core`, `rustdroid-device` | UI crates |
| `rustdroid-plugin` | `crates/rustdroid-plugin` | Deferred | Plugin interfaces and capability declarations. Created only when plugin requirements are approved. | `rustdroid-core` | Concrete backends |
| `rustdroid-desktop` | `apps/desktop` | M10 | egui/eframe dashboard, device and image managers, settings, performance view, ADB console. Host-side rendering uses wgpu where appropriate. | `rustdroid-core`, `rustdroid-ipc`, `rustdroid-monitor`, UI-facing types | Direct QEMU process control |
| `rustdroid-daemon` | `apps/daemon` | M3 onward | Long-running service that owns VM instances, management sockets, and shared state. | `rustdroid-core`, `rustdroid-ipc`, `rustdroid-vm`, `rustdroid-qemu`, `rustdroid-platform` | egui/eframe |

## Rules for adding a crate

1. The crate must contain working code for a current milestone. No placeholder
   crates.
2. Add its dependencies to the workspace table and pin the version.
3. Record its responsibility and allowed dependencies in this document before
   merging.
4. Keep OS-specific code inside `rustdroid-platform`, except for small,
   documented, platform-gated modules approved for a specific crate.
5. Do not add `unsafe_code = "allow"` at workspace level. If a module needs
   unsafe, scope the exception to that module and add a `SAFETY:` comment for
   each block. FFI modules need tests and a review note. The M2 platform
   modules use one narrow `allow(unsafe_code)` attribute for their FFI calls.
6. Update [ARCHITECTURE.md](ARCHITECTURE.md) if the dependency direction changes.

## Enforcement

The M3 graph is still small enough to audit directly: `rustdroid-core` and
`rustdroid-platform` have no RustDroid dependency; `rustdroid-hypervisor`
depends on `rustdroid-core` and `rustdroid-platform`; `rustdroid-vm` depends on
`rustdroid-core` and `rustdroid-hypervisor`; `rustdroid-qemu` depends on
`rustdroid-core`, `rustdroid-hypervisor`, and `rustdroid-vm` (never the
reverse: `rustdroid-vm` has no QEMU dependency); and `rustdroid-cli` depends on
`rustdroid-core` and `rustdroid-hypervisor`. CI must add a dependency-graph
check with an explicit allow-list as more crates appear. Until that check
exists, this document is the review rule, not an automated guarantee.
