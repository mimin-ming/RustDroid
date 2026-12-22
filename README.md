# RustDroid

RustDroid is a cross-platform Android virtualization platform with a Rust
workspace. It uses native hardware virtualization and QEMU as the virtual
machine engine. It does not emulate a CPU in software.

## Current status

M1, M2, and M3 are implemented and tested locally on Windows x64. M2 checks
host virtualization capability on Windows WHPX, Linux KVM, and macOS
Hypervisor.framework. M3 adds QEMU discovery and control through QMP and a VM
lifecycle library API. With QEMU 11.2.0 and WHPX on Windows x64, the x86_64
real-QEMU tests pass. M5 adds image import, storage, extended QEMU arguments,
boot detection, and `rustdroid boot`. An Android 11 x86_64 image prints kernel
and `init` logs with `earlycon`, but boot does not complete yet. Linux, macOS,
and aarch64 are unverified.

Implemented now:

- A Cargo workspace with `rustdroid-core`, `rustdroid-platform`,
  `rustdroid-hypervisor`, `rustdroid-vm`, `rustdroid-qemu`, and
  `rustdroid-cli`.
- Shared types for host platform, CPU architecture, Android 10 through 16,
  hardware virtualization backends, validated VM identifiers, and VM lifecycle
  states.
- Typed errors, strict TOML configuration, structured logging, and host
  diagnostics.
- Host capability probes for WHPX, KVM, and Hypervisor.framework with explicit
  capability states, evidence, checks, and remediation text.
- `rustdroid doctor [--json]` with exit codes 0 (available), 1 (unavailable),
  and 2 (usage or internal error).
- `rustdroid-vm`: serialized `VmController` and `VmBackend` trait with
  capability and guest-architecture checks before launch.
- `rustdroid-qemu`: QEMU discovery and version checks, argument builder that
  rejects `tcg`, QMP client and transport, and a backend that starts QEMU
  paused, proves the accelerator through QMP, confirms state, and handles stop
  timeout and crashes.
- `rustdroid images import`, `images list`, and `devices list`.
- `rustdroid boot --store <DIR> --image <ID> --device <NAME>` with optional
  `--vnc-port` and `--boot-timeout`, using boot-layout validation, storage
  helpers, and console boot detection.
- Unit tests, public-interface tests, process-level CLI tests, fake-backend
  and fake-QEMU lifecycle tests, gated real-QEMU tests (verified with QEMU
  11.2.0 and WHPX on Windows x64), and a GitHub Actions CI workflow for Linux,
  Windows, and macOS.

Not implemented yet: a completed Android boot, guest shutdown, graphics, input,
ADB, networking, audio, the desktop UI, and packaging. See
[KNOWN_LIMITATIONS.md](docs/KNOWN_LIMITATIONS.md).

## Quick start

Rust 1.85 or later is required. The M3 workspace was verified with Rust 1.100.1.
A QEMU installation is needed for real VM control, not for building or for the
fake-helper tests.

```bash
# Build and test
cargo build --workspace
cargo test --workspace --all-targets --all-features

# Check whether this host can accelerate a VM
cargo run -p rustdroid-cli -- doctor
cargo run -p rustdroid-cli -- doctor --json

# Show host and build diagnostics
cargo run -p rustdroid-cli -- diagnostics
cargo run -p rustdroid-cli -- diagnostics --json

# Import an image and boot it (stops after boot timeout or completion)
cargo run -p rustdroid-cli -- images import <SOURCE> --id <ID> --store <DIR>
cargo run -p rustdroid-cli -- boot --store <DIR> --image <ID> --device generic-x86_64
```

On Windows with the GNU Rust toolchain, use `./scripts/cargo.sh` instead of
`cargo` if `dlltool` is not on `PATH`. The wrapper adds the toolchain's
self-contained tools. See [BUILDING.md](docs/BUILDING.md).

## Documentation

- [ARCHITECTURE.md](docs/ARCHITECTURE.md)
- [CRATE_STRUCTURE.md](docs/CRATE_STRUCTURE.md)
- [ROADMAP.md](docs/ROADMAP.md)
- [MILESTONES.md](docs/MILESTONES.md)
- [BUILDING.md](docs/BUILDING.md)
- [TESTING.md](docs/TESTING.md)
- [KNOWN_LIMITATIONS.md](docs/KNOWN_LIMITATIONS.md)
- [M1 completion report](docs/reports/M1_COMPLETION_REPORT.md)
- [M2 completion report](docs/reports/M2_COMPLETION_REPORT.md)
- [M2 plan: hardware detection](docs/plans/M2_HARDWARE_DETECTION.md)
- [M3 completion report](docs/reports/M3_COMPLETION_REPORT.md)
- [M3 plan: QEMU integration](docs/plans/M3_QEMU_INTEGRATION.md)

## License

RustDroid source code is licensed under the MIT License. See
[LICENSE](LICENSE) and [docs/LICENSING.md](docs/LICENSING.md). RustDroid does
not redistribute Android or Google components.
