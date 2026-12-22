# M5 Completion Report

Date: 2026-12-18
Scope: Android boot integration groundwork: boot-layout validation, storage
helpers, extended QEMU arguments, loopback display, the `rustdroid boot`
command, and console boot detection.
Status: Partially implemented and locally tested on Windows x64. QEMU 11.2.0 is
installed and the x86_64 real-QEMU tests pass under WHPX. An Android 11 x86_64
image now prints kernel and `init` output, but boot does not yet complete. The
aarch64 path is unverified on hardware.

## 1. What was implemented

- `rustdroid-android`:
  - `ImageFileRole::REQUIRED_BOOT_ROLES`, `is_required_for_boot`, and `Display`.
  - `ImageMetadata::validate_boot_layout`, rejecting images missing a required
    boot role (kernel, ramdisk, system, data). Vendor is optional.
  - First boot target is x86_64 with Android 12 (API 31); Android 13+
    `init_boot` handling is a documented follow-up.
- `rustdroid-storage`:
  - `available_bytes`, `acquire_exclusive_lock`, and `publish_file` helpers.
  - `create_qcow2_overlay`, which writes a minimal qcow2 v3 image using the
    base as its backing file, writes to a temporary path first, and publishes
    only after initialization. The base file is only read.
- `rustdroid-vm::boot`:
  - `GuestChannel`, `detect_boot`, `BootDetectionConfig`, `BootOutcome`, and
    `BootError`.
  - Two-stage detection: wait for guest transport, then poll
    `sys.boot_completed` (fallback `dev.bootcomplete`), plus console markers
    `VIRTUAL_DEVICE_BOOT_COMPLETED` and `VIRTUAL_DEVICE_BOOT_FAILED`.
  - Configurable timeout (default 300s), transport timeout, and poll
    interval. Timeout and zero intervals are rejected when enabled.
  - `ConsoleLogChannel` reads the serial console log file. It does not
    resolve guest properties, so completion comes from console markers only.
  - A new `BootError::Console` variant reports console file and transport
    errors.
- `rustdroid-qemu`:
  - `DisplayMode` (`None` or VNC on `127.0.0.1` only), `DriveSpec`,
    `DriveFormat`, and `QemuLaunchSpec`.
  - `QemuBackendConfig` gains `vcpu_count`, `cpu`, `kernel`, `ramdisk`,
    `drives`, `kernel_cmdline`, `serial_log`, and `display`.
    `build_qemu_args` renders `-smp`, `-cpu`, `-kernel`, `-initrd`,
    `-drive`, `-append`, `-serial file:<path>`, and `-vnc`/`-display`.
    `-append` is emitted only when a kernel is present, because QEMU rejects
    it without `-kernel`.
  - A `DriveSpec` with `pci_address` becomes `if=none` plus
    `-device virtio-blk-pci,drive=...,addr=0xN`. The Android config pins the
    system drive at slot 1 so `boot_devices` stays `pci0000:00/0000:00:01.0`.
  - VNC mode adds `-device VGA` because `-nodefaults` removes the default VGA
    device.
  - `QemuBackend` logs the full command line with `tracing::info!` and exposes
    `stderr_tail()`. QEMU stderr chunks are logged at `debug`. On early VM exit
    the `Failed` detail includes the stderr tail; on a boot timeout the VM is
    still running, so stderr is visible only with `--log-level debug`.
  - `start_inner` validates memory and vCPU counts, kernel/ramdisk/drive file
    existence, and runs before QEMU discovery.
  - Loopback VNC is guaranteed by construction (no host field; `127.0.0.1`
    hardcoded). `DisplayMode::Vnc { port }` takes a TCP port in `5900..=5999`;
    QEMU receives display number `port - 5900`, so `--vnc-port 5901` listens
    on TCP 5901.
- `apps/cli`:
  - `rustdroid boot --store <DIR> --image <ID> --device <NAME>` with optional
    `--vnc-port <PORT>` (TCP 5900 through 5999) and `--boot-timeout <SECONDS>`
    (default 300). It
    checks host virtualization, maps the image and device profile to a QEMU
    config, and starts one VM with VM id `boot-vm`.
  - The serial console log path is
    `<store>/data/<image_id>/boot-vm/console.log`. QEMU writes it through
    `-serial file:<path>`. The command deletes a stale console log before
    QEMU starts, so an old marker cannot cause an instant completed boot.
  - After start, the command runs `detect_boot` on the console log while
    polling `VmController::status()` once per second, prints the outcome, and
    stops the VM. A VM that exits early is reported as `Failed` with its exit
    code and backend detail. A failed boot exits with code 1; stop failures
    are reported, not discarded.
  - `apps/cli/src/boot_config.rs` maps image metadata, storage root, and
    device profile to `QemuBackendConfig`. The default cmdline always has
    `androidboot.hardware=ranchu qemu=1`, `androidboot.console`, and
    `androidboot.boot_devices=pci0000:00/0000:00:01.0`. With a console log it
    adds `console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8` for x86_64 or
    `console=ttyAMA0,115200n8 earlycon=pl011,0x9000000` for aarch64; without
    a console log the `console=`/`earlycon=` part is omitted. Default machine
    types: `q35` for x86_64 and `virt` for aarch64. Default CPU model: unset
    for x86_64 and `max` for aarch64, because the `virt` machine defaults to a
    32-bit CPU on older QEMU releases.

## 2. Files added or changed

Added:

- `crates/rustdroid-vm/src/boot.rs`
- `apps/cli/src/boot_config.rs`
- `apps/cli/tests/boot_config.rs`
- `crates/rustdroid-qemu/tests/real_qemu.rs`
- `crates/rustdroid-qemu/tests/fixtures/boot/` (x86_64 and aarch64 kernels,
  initramfs archives, and `README.md` with source and license notes)
- `docs/reports/M5_COMPLETION_REPORT.md`

Changed:

- `apps/cli/src/main.rs`
- `apps/cli/src/lib.rs`
- `apps/cli/Cargo.toml`
- `crates/rustdroid-android/src/lib.rs`
- `crates/rustdroid-storage/src/lib.rs`
- `crates/rustdroid-qemu/src/args.rs`
- `crates/rustdroid-qemu/src/backend.rs`
- `crates/rustdroid-qemu/tests/qemu_backend.rs`
- `docs/plans/M5_ANDROID_BOOT.md`
- `docs/ANDROID_IMAGES.md`, `docs/STORAGE.md`, `docs/VIRTUALIZATION.md`,
  `docs/KNOWN_LIMITATIONS.md`, `docs/CRATE_STRUCTURE.md`, `docs/MILESTONES.md`

## 3. Verification

Environment: Windows x64, `x86_64-pc-windows-gnu`.

Commands run with `scripts/cargo.sh`:

```text
fmt --all
clippy --workspace --all-targets --all-features -- -D warnings
test -p rustdroid-android -p rustdroid-storage -p rustdroid-vm -p rustdroid-qemu
```

All commands exited with status 0. Test counts:

| Suite | Passed |
| --- | ---: |
| `rustdroid-android` | 27 |
| `rustdroid-storage` | 14 |
| `rustdroid-vm` (9 boot detection) | 17 |
| `rustdroid-qemu` | 15 unit + 14 backend + 2 real-QEMU |
| `rustdroid-cli` | 2 unit + 6 boot_config + 13 CLI |

With QEMU 11.2.0 installed on Windows x64, the `real_qemu` integration tests
passed under WHPX. The console boot test booted the committed x86_64 Linux
kernel and initramfs with `-kernel`, `-initrd`, and `-append`, and detected
`VIRTUAL_DEVICE_BOOT_COMPLETED` from the serial console. The aarch64 fixture
was not run, because WHPX on x86_64 cannot run an aarch64 guest. Fixture
provenance and license notes are in
`crates/rustdroid-qemu/tests/fixtures/boot/README.md`.

A real Android 11 x86_64 image (`android11-x86-gki`: Cuttlefish GKI bzImage
kernel, LZ4 ramdisk, Android 11 GSI `system.img`, Android 10 `userdata.img`)
was imported and booted. The kernel needs `earlycon` to send output to
`ttyS0`; with `console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8` the guest
printed 35 KiB of kernel and `init` logs and reached `recovery`, which then
crashed with signal 6 repeatedly. Boot did not complete, `detect_boot` timed
out, and `rustdroid boot` exited with code 1.

An experiment with `androidboot.force_normal_boot=1` (manual QEMU, 45 s) made
`init` skip `recovery` and log
`First stage mount skipped (missing/incompatible/empty fstab in device tree)`
and `execv("/system/bin/init") failed: No such file or directory`, then
`reboot: Restarting system with command 'bootloader'`. The generic ramdisk has
no fstab for the virtio system drive, so the system partition is not mounted.
The next step is a ramdisk with a matching fstab, not a code change.

## 4. Known limitations

- No real Android image has completed boot yet, so exit criteria 2-4 are not
  met. The Android 11 attempt reaches `init` but fails in `recovery`; with
  `force_normal_boot=1`, first-stage mount has no fstab and `/system/bin/init`
  is missing.
- Only x86_64 has run on real QEMU (QEMU 11.2.0, WHPX). aarch64 is unverified
  on hardware, including its `boot_devices` and `earlycon` values.
- ADB is not implemented. Console boot detection reads serial markers only
  and does not resolve `sys.boot_completed`.
- `create_qcow2_overlay` produces a minimal qcow2 v3 image. `qemu-img check`
  (QEMU 11.2.0) reported no errors on a created overlay.
- The VM crate does not carry boot image paths or device profiles; boot inputs
  are supplied through `QemuBackendConfig`.
- Linux, macOS, and remote CI were not run.

## 5. Exit criteria status

| Criterion | Status |
| --- | --- |
| Crates build, format, Clippy, tests pass locally | Met on Windows x64. |
| At least one real host boots one real Android image | Not met: the Android 11 x86_64 attempt reaches `init` but fails in `recovery`. The x86_64 Linux fixture boots under real QEMU. |
| User data persists across a normal restart | Not tested: real QEMU runs happened, but boot did not complete. |
| Corrupt base image fails startup clearly | Partially met by validation code; unverified on hardware. |
| No software CPU emulation | Met by design. |
| Display output on loopback only | Met by construction and unit tests. |
| Untested hosts and layouts listed as blocked | Met. |

## 6. Next milestone

M6: guest GPU backend, display transport, pacing, and scaling. M6 replaces
the inspection-only display from M5 with an accelerated path. QEMU 11.2.0 is
installed on the Windows x64 host; the remaining M5 blocker is a bootable
Android image that reaches boot completion.