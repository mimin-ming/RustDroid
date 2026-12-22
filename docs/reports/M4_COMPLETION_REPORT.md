# M4 Completion Report

Date: 2026-12-18
Scope: Android image metadata, import, verification, device profiles, and the
CLI flow for directory and zip archive import, image listing, and device
profile listing.
Status: Foundation implemented and locally tested on Windows x64 with synthetic
images. Real Android image layouts, persistent VM storage, and boot integration
are not implemented; they remain M5 work.

## 1. What was implemented

- `rustdroid-storage`:
  - `StorageRoot` with validation; `ManagedImagePaths` deriving `images/<id>`
    and `images/<id>.staging` paths from a validated id.
  - Atomic directory publishing (`publish_staging`) and `remove_dir_all_if_exists`.
  - SHA-256 file verification and declared-size checks.
  - Path component and relative-path validation helpers (separators, `..`,
    absolute paths, Windows drive prefixes and device/ADS names) reused by the
    Android crate.
- `rustdroid-android`:
  - `ImageId` with strict validation (no separators, `..`, empty, or overlong).
  - `ImageFormat` (`Raw`, `Qcow2`, `Directory`, `Archive`) and `ImageFileRole`.
  - `ImageFile` with path validation and size/checksum fields.
  - `ImageMetadata` with `validate()` (id, paths, checksums, total size vs file
    sum, architecture, Android version).
  - `ImageManifest` and `into_metadata`.
  - `ImageCatalog` with `load` (validates every entry, rejects duplicates and
    read/parse errors; scan only accepts directories whose name matches
    `metadata.id`, so `*.staging` dirs are excluded) and atomic `save`
    (temp file + rename, temp cleanup on error).
  - `import_image` (directory) and `import_image_archive` (zip), rejecting
    unsafe entry paths, duplicate entries, non-regular entries, unexpected
    entries, size mismatches, and oversized content before publishing.
  - Architecture compatibility via `compatible_with_host` /
    `require_compatible_host`.
- `rustdroid-device`:
  - `DeviceProfile`, `DisplayConfig`, `DeviceCatalog` with validation and
    architecture compatibility checks; generic profiles for `x86_64` and
    `aarch64`.
- CLI (`apps/cli/src/main.rs`):
  - `images import` (directory or zip) with `--id`, `--store`, `--max-bytes`,
    `--device`, `--json`.
  - `images list` with `--store`, `--json`.
  - `devices list` with `--arch`, `--json`.
  - Import loads the catalog first, validates host/device compatibility, and
    removes the published image dir if catalog save fails.

## 2. Files added or changed

Added:

- `crates/rustdroid-storage/src/lib.rs` (storage foundation; present since M3
  continuation)
- `crates/rustdroid-android/src/lib.rs`
- `crates/rustdroid-device/src/lib.rs`
- `docs/reports/M4_COMPLETION_REPORT.md`

Changed:

- `apps/cli/src/main.rs` (images and devices commands)
- `docs/ANDROID_IMAGES.md`, `docs/CRATE_STRUCTURE.md`, `docs/MILESTONES.md`
- `CHANGELOG.md`

## 3. Verification

Environment: Windows x64, Rust 1.85+, `x86_64-pc-windows-gnu`, GNU toolchain.

Commands run with `scripts/cargo.sh`:

```text
fmt --all --check
clippy --workspace --all-targets --all-features -- -D warnings
test --workspace --all-targets --all-features
```

All commands exited with status 0. Test counts:

| Suite | Passed | Failed |
| --- | ---: | ---: |
| `rustdroid-android` | 22 | 0 |
| `rustdroid-storage` | 8 | 0 |
| `rustdroid-device` | 3 | 0 |
| `rustdroid-cli` unit | 1 | 0 |
| `rustdroid-cli` process | 13 | 0 |
| `rustdroid-core` unit | 7 | 0 |
| `rustdroid-core` integration | 14 | 0 |
| `rustdroid-hypervisor` | 9 | 0 |
| `rustdroid-platform` | 2 + 1 | 0 |
| `rustdroid-vm` lifecycle | 8 | 0 |
| `rustdroid-qemu` unit | 11 | 0 |
| `rustdroid-qemu` backend | 12 | 0 |
| `rustdroid-qemu` real QEMU | 1 | 0 (SKIPPED) |
| **Total** | **112** | **0** |

## 4. Known limitations

- Real Android image layouts are not implemented; no real Android image has
  been imported or booted.
- Persistent VM storage (overlays, locks, free-space checks) is not
  implemented; it starts in M5.
- `--device` only checks architecture compatibility; it does not persist a
  binding.
- Linux, macOS, and remote CI were not run.
- No real QEMU binary is installed locally; real boot verification is blocked.

## 5. Exit criteria status

| Criterion | Status |
| --- | --- |
| Foundation crates build, format, Clippy, and tests pass locally | Met on Windows x64. |
| Image import rejects unsafe paths, bad checksums, size mismatches, oversized content | Met by code and tests (synthetic images). |
| Catalog persists and lists imported images, including across imports | Met by code and tests. |
| Architecture compatibility enforced, no software CPU fallback | Met. |
| Real Android image layout supported | Not met; deferred to M5 research. |
| Hardware/boot verification | Blocked: no QEMU binary and no real image. |

## 6. Next milestone

M5: Android kernel and system boot, storage, display, boot detection. M5
connects a verified image to the M3 QEMU backend, provides kernel/ramdisk/
system/vendor data for the chosen layout, uses read-only base image data with a
writable persistent overlay, detects boot completion from a real guest signal,
and fails startup clearly on corrupt images. M5 requires a plan and real Android
image research before implementation.
