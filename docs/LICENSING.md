# Licensing

Status: M3. This is an engineering record, not legal advice.

## Project license

RustDroid source code in this repository is licensed under the MIT License. See
the root [LICENSE](../LICENSE) file.

## Direct dependencies

Versions are pinned in the workspace `Cargo.toml` and resolved in `Cargo.lock`.
License and minimum Rust version data were read with `cargo info` on 2026-12-16.

| Crate | Version | License | Minimum Rust | Used by |
| --- | --- | --- | --- | --- |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | 1.71 | core, hypervisor, vm, qemu, CLI |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | 1.77 | core, hypervisor, vm, qemu |
| `toml` | 1.2.3 (resolved `1.2.3+spec-1.1.0`) | MIT OR Apache-2.0 | 1.85 | core |
| `tracing` | 0.1.45 | MIT | 1.71 | core |
| `tracing-appender` | 0.2.6 | MIT | 1.63 | core |
| `tracing-subscriber` | 0.3.24 | MIT | 1.71 | core |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | 1.85 | CLI |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | 1.71 | core tests, hypervisor tests, vm tests, qemu, CLI |
| `anyhow` | 1.0.105 | MIT OR Apache-2.0 | 1.68 | CLI |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | 1.63 | core tests, qemu runtime directories |
| `tokio` | 1.54.2 | MIT | 1.85 | vm, qemu |
| `async-trait` | 0.1.92 | MIT OR Apache-2.0 | 1.71 | vm, qemu |
| `windows-sys` | 0.101.0 | MIT OR Apache-2.0 | 1.85 | platform (Windows) |
| `libc` | 0.2.191 | MIT OR Apache-2.0 | 1.65 | platform (Linux, macOS) |

The resolved versions of transitive dependencies are recorded in `Cargo.lock`.
They are not individually audited yet. Cargo resolved versions compatible
with the workspace minimum Rust version of 1.85.

## External components

- **QEMU** is not bundled or linked. M3 discovers and invokes a separately
  installed QEMU executable. QEMU licensing and distribution terms apply to
  that separate program and must be reviewed before packaging. RustDroid does
  not download QEMU.
- **Android images** are supplied by the user or downloaded from their source.
  RustDroid must not redistribute proprietary Android or Google components
  without authorization. Google Play services and vendor components are not
  included.
- **Real-QEMU boot test fixtures** are committed binaries under
  `crates/rustdroid-qemu/tests/fixtures/boot/`. They contain an Alpine Linux
  3.17 kernel (GPL-2.0-only), BusyBox 1.36.1 from Alpine minirootfs 3.20.9
  (GPL-2.0-only), and the musl libc loader (MIT). Source URLs, checksums,
  and license notes are in the fixture `README.md`. These are test fixtures
  only and are not Android images.
- **Fonts, icons, and assets** added later need a recorded source and license
  before they enter the repository.

## Audit status

M1 checks direct dependency licenses only. A full license report, transitive
license review, advisory audit, and packaging license review remain planned for
M15. No statement here guarantees that future dependencies or packaged
artifacts have completed that audit.
