# Android Images

Status: partially implemented. M4 foundation crates exist for storage, Android
image metadata/import/verification, device profiles, and the CLI flow for
directory and zip archive import, device profile listing, and device
compatibility checks. M5 adds boot-layout validation for a direct QEMU image
set and a qcow2 overlay helper. An Android 11 x86_64 image prints kernel and
`init` output under QEMU 11.2.0 with `earlycon`, but boot does not yet
complete. aarch64 is unverified on hardware.

## Supported range

- Android 10 through Android 16, validated by `AndroidVersion`.
- API level mapping uses the first API level of each major release: 10 -> 29,
  11 -> 30, 12 -> 31, 13 -> 33, 14 -> 34, 15 -> 35, 16 -> 36. Android 12L is
  treated as a minor release of Android 12 (API level 32) and is not a separate
  version value.
- Guest architectures: `aarch64` (ARM64) and `x86_64`, where the host and
  hardware backend can run them natively.

## Licensing and distribution

RustDroid must not redistribute proprietary Android or Google components
without authorization. Image support is for official images obtained by the
user and user-provided images. RustDroid does not bundle Google Play services,
Google APIs, or vendor binaries. Any future download helper must show the
source, license, and checksum before use and must not bypass the source's terms.

## M4 image management

M4 provides a typed image record and an import flow from a directory or a zip
archive. Archive import rejects unsafe entry paths, duplicate entries, symlinks
or other non-regular entry types, unexpected entries, size mismatches, and
oversized content before publishing. The CLI exposes `images import`, `images list`, and `devices list`. Imported images are persisted under the storage root and can be listed later.

1. **Metadata**: image name, Android major version, API level, guest
   architecture, image format, source, file list, checksums, and size. Metadata
   is validated as untrusted input.
2. **Import**: import from a user-selected directory or archive into a managed
   location. Reject path traversal, absolute paths in archives, unexpected file
   types, and oversized or expanding content.
3. **Verification**: check declared sizes and checksums before the image enters
   the catalog. If an archive contains a manifest checksum, verify every
   required file. A checksum mismatch is an error, never a warning.
4. **Atomic catalog updates**: import into a temporary location and publish the
   image record only after verification succeeds. Failed imports leave no usable
   partial entry.
5. **Architecture compatibility**: compare the image architecture with the host
   architecture and backend capability. Cross-architecture images are rejected
   because RustDroid does not use software CPU emulation.
6. **Device profile compatibility**: check an image against a compatible
   device profile and hardware configuration. Profiles are defined in
   `rustdroid-device`. The CLI `--device` option performs this check only; it
   does not persist a binding.

The exact image layout and supported containers will be documented after
research with real Android images. No format is claimed supported in M1.

## M5 boot layout

M5 connects a verified image to QEMU through the M3 VM backend. The supported
layout is direct QEMU boot of AOSP build artifacts (`aosp_x86_64` first, then
`aosp_arm64`) on standard machine types (`q35` / `virt`) with virtio devices.
See the detailed plan in [M5_ANDROID_BOOT.md](plans/M5_ANDROID_BOOT.md).

- Required boot roles: `kernel`, `ramdisk`, `system`, `data`. `vendor` is
  optional. Android 13+ `init_boot` handling is a documented follow-up, not
  part of the first target (Android 12, API 31).
- `ImageMetadata::validate_boot_layout` rejects an image that is missing any
  required boot role.
- `ImageFileRole::REQUIRED_BOOT_ROLES`, `is_required_for_boot`, and `Display`
  are implemented in `rustdroid-android`.
- QEMU arg mapping uses the first file for each role.
- Boot completion is detected from `sys.boot_completed` (fallback
  `dev.bootcomplete`) plus console markers `VIRTUAL_DEVICE_BOOT_COMPLETED` /
  `VIRTUAL_DEVICE_BOOT_FAILED`.
- The default cmdline sets `androidboot.hardware=ranchu qemu=1`,
  `androidboot.console`, and `androidboot.boot_devices=pci0000:00/0000:00:01.0`.
  The system drive is pinned at PCI slot 1 to match it. With a console log the
  cmdline also sets `console=` and `earlycon`; the Android 11 GKI kernel prints
  nothing to `ttyS0` without `earlycon`.
- User data persists via a per-VM qcow2 overlay with the initial userdata as
  backing file (`rustdroid-storage::create_qcow2_overlay`).

## Error behavior

| Condition | Required behavior |
| --- | --- |
| Unsupported Android version | Reject with the supported range (10 through 16). |
| Unsupported guest architecture | Reject with the host and backend compatibility reason. |
| Missing required image file | Reject with the missing file name. |
| Checksum mismatch | Reject and identify the file; do not import it. |
| Archive path traversal or unsafe entry | Reject the archive; write nothing outside the import directory. |
| Image larger than the configured limit | Reject with the declared and allowed sizes. |
| Corrupt base image at boot | Fail startup with a clear error; do not silently replace or repair it. |

M1 implements none of these image checks. Only the Android version value and
its API mapping exist.
