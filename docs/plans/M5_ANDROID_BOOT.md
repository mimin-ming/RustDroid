# M5 Implementation Plan: Android Boot Integration

Status: in progress. Boot-layout validation, storage helpers, QEMU config
mapping, the `rustdroid boot` command, console boot detection, and a
real-QEMU integration test are implemented. QEMU 11.2.0 is installed on the
Windows x64 host and the x86_64 real-QEMU tests pass under WHPX. An Android 11
x86_64 image now prints kernel and `init` output to the serial console with
`earlycon`, but boot does not yet complete. The aarch64 path is unverified on
hardware.

## Goal

Boot a verified Android image with the M3 QEMU backend and keep its user
data across normal restarts. Detect a completed boot from a real guest
signal. Fail startup clearly when the image or storage is corrupt. Expose
display output for inspection without claiming guest GPU acceleration.

## Desk research findings (not hardware-verified)

These findings come from public documentation and desk research, plus a
limited Windows x64 spike with QEMU 11.2.0 and WHPX. Only x86_64 has been
tried on real QEMU; aarch64 remains unverified on hardware.

Findings:

1. **Image set**: Target direct QEMU boot of AOSP build artifacts
   (`aosp_x86_64` / `aosp_arm64`): kernel, ramdisk, system, vendor
   (optional), and a small userdata. Standard machine types (`q35`, `virt`)
   with virtio devices. This avoids goldfish-specific machine types.
2. **Boot property**: `sys.boot_completed` equals `1` is the readiness
   signal. `adb wait-for-device` only means ADB transport is up. For images
   below API 28, fall back to `dev.bootcomplete`.
3. **Console markers**: Cuttlefish-style images may emit
   `VIRTUAL_DEVICE_BOOT_COMPLETED` / `VIRTUAL_DEVICE_BOOT_FAILED` on the
   console. Parse these when present.
4. **Storage**: Use a qcow2 overlay per VM with the initial userdata as
   backing file. Keep the base read-only. Lock the overlay exclusively.
5. **Display**: VNC on 127.0.0.1 for inspection, or none. Loopback only.
6. **Android 13+ (follow-up)**: the generic ramdisk may move to
   `init_boot`. This is a documented follow-up, not part of the first
   target (Android 12).

Observed in the x86_64 spike:

- `q35` with virtio drives works for the Android 11 GKI kernel; the kernel is
a bzImage and the ramdisk is LZ4 compressed.
- The kernel needs `earlycon` to print any output to `ttyS0` under QEMU; with
`console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8` kernel and `init` logs
appear, but boot still fails in `recovery`.
- With `-nodefaults`, auto devices start at PCI slot `00:01.0`. The system
drive is pinned at slot `0x1` with `-device virtio-blk-pci,addr=0x1`, so it
matches `boot_devices` `pci0000:00/0000:00:01.0`; VGA and other drives take
the next free slots (`00:02.0`, `00:03.0`, ...), so their addresses depend on
which devices are present. The aarch64 value is unverified.
- VNC needs an explicit display device because `-nodefaults` removes the
default VGA device; `-device VGA` is added for VNC mode.
- QEMU `-vnc host:N` takes a display number, not a TCP port: display `N`
listens on TCP `5900 + N`. The CLI `--vnc-port` value is a TCP port in
`5900..=5999`, and `build_qemu_args` emits `-vnc 127.0.0.1:<port - 5900>`, so
`--vnc-port 5901` listens on TCP 5901.

- With `androidboot.force_normal_boot=1` added to the cmdline (45 s paused-exit
  experiment, 2026-12-22), `init` skips `recovery` and logs
  `First stage mount skipped (missing/incompatible/empty fstab in device tree)`
  and `execv("/system/bin/init") failed: No such file or directory`, then
  `reboot: Restarting system with command 'bootloader'`. The generic
  Cuttlefish ramdisk has no fstab for the virtio system drive, so the system
  partition is not mounted. The next step is a ramdisk with a matching fstab
  or a device-tree/fstab path, not a code change.

Still unverified:

- Exact machine type and device list for aarch64.
- QEMU image locking behavior across platforms.
- Boot timing and a safe default timeout for a completed Android boot.

## Prerequisites

- M3 QEMU backend with native accelerator proof.
- M4 image import, verification, catalog, and device profiles.
- A real QEMU binary on at least one host. **Met**: QEMU 11.2.0 is installed
  on the Windows x64 host.
- A real Android image set obtained by the user (official or user-provided;
  RustDroid does not redistribute Android components).

## Scope

In scope:

- Real Android image layout research and a documented supported layout.
- Boot image role validation (kernel, ramdisk/initrd, system, vendor,
  userdata, optional cache).
- Read-only base image data plus a writable per-VM overlay or userdata image.
- Persistent user data across normal restarts.
- Display output for inspection (framebuffer or VNC), without guest GPU
  acceleration (that is M6).
- Boot completion detection from a real guest signal.
- Boot failure detection with a timeout and guest diagnostics.
- Clear failure on corrupt base image or storage.
- File locking so one writer uses a writable disk.

Out of scope:

- Guest GPU acceleration, frame pacing, and scaling (M6).
- Input devices (M7).
- ADB, networking, and audio (M8).
- Desktop UI and daemon (M10).
- Snapshots, cloning, and import/export (M11).

## Image layout decision

Implementation target (revised after review): boot a direct QEMU image set
built by AOSP (`aosp_x86_64` or `aosp_arm64`) on standard machine types
(`q35` / `virt`) with virtio devices. This is simpler than the Android
Emulator AVD path and better fits a QEMU supervisor. The first boot target
uses x86_64 and Android 12 (API 31).

Desk research shows there is no single layout for every "Android on QEMU"
setup. RustDroid targets direct QEMU boot of AOSP build artifacts
(`aosp_x86_64` first, `aosp_arm64` later) on standard machine types
(`q35` / `virt`) with virtio devices. This is a provisional choice from
desk research, not a verified finding; the real-hardware spike must
confirm the machine type and device list.

Supported roles for M5:

| Role | Required | Notes |
| --- | --- | --- |
| `kernel` | Yes | Kernel image from the AOSP build (or architecture equivalent). |
| `ramdisk` | Yes | `ramdisk.img`. Android 13+ may use `init_boot`; that is a documented follow-up, not part of the first target. |
| `system` | Yes | `system.img` (ext4 inside). May be one file in `super.img` layouts; M5 supports the classic split layout first. |
| `vendor` | No | `vendor.img` when present. |
| `data` | Yes | Initial `userdata.img`; published as a writable per-VM image. |
| `other` | No | Supporting files such as cache. |

Rules:

1. An image must have at least kernel, ramdisk, system, and data.
2. File extensions stay limited to the current allow-list (`img`, `raw`,
   `bin`, `qcow2`, `sparse`). Android sparse images must be converted to
   raw before import; M5 does not silently convert.
3. The image metadata does not change shape. M5 adds a boot-layout
   validation step on top of `ImageMetadata::validate`.
4. Architecture and Android version range stay 10 through 16 and x86_64 /
   aarch64.
5. Duplicate roles are allowed in image metadata (import does not reject
   them). `ImageMetadata::file_for_role` returns the first file for a role.
   QEMU arg mapping uses the first file for each role.

Cuttlefish uses its own launcher and bundle. M5 does not try to launch
Cuttlefish bundles directly. A later milestone may add a Cuttlefish adapter.

## Crates and boundaries

- **`rustdroid-android`**: add boot-layout validation helpers. No QEMU or
  storage locking code here.
- **`rustdroid-storage`**: add overlay creation, exclusive file locking,
  free-space checks, and atomic publish helpers for writable images.
- **`rustdroid-vm`**: no boot-data fields on `VmStartRequest`/`VmLaunch`;
  boot inputs are supplied through `QemuBackendConfig`. The VM crate still
  does not depend on QEMU or `rustdroid-device`.
- **`rustdroid-qemu`**: extend `QemuBackendConfig` and `build_qemu_args` to
  accept kernel, ramdisk, machine type, drives, display, vCPU count, and
  memory. It depends on `rustdroid-vm` types only for the backend interface.
- **`rustdroid-device`**: no change; its `DeviceProfile` already carries
  vCPU count, memory, and display.

An application or future daemon composes the controller with the backend and
supplies boot data. No crate gains a reverse dependency.

## Storage design

Follow `STORAGE.md`:

1. **Base image data**: read-only verified files under
   `root/images/<id>/`. Never modified by a running VM.
2. **Writable user data**: one overlay per VM under
   `root/data/<image_id>/<vm_id>/`. For the first implementation use a
   qcow2 overlay with the initial `userdata.img` as backing file. If the
   backing file is raw, create the overlay with `-F raw`.
3. **Locking**: acquire an exclusive OS lock on the writable overlay before
   opening it. A second start fails with "already in use".
4. **Free space**: check available host space before creating the overlay.
   Report actual and required bytes.
5. **Interrupted creation**: write to a temporary path and publish only
   after initialization succeeds.
6. **Corrupt base image**: fail startup with a clear error. Do not repair or
   replace it.
7. **Crash recovery**: report that a recovery check may be needed. Do not
   auto-repair.

Overlay lifecycle:

- First start of a VM: create the overlay from the initial userdata image.
- Later start: reuse the existing overlay.
- "Wipe data": remove the overlay and recreate it from the initial image.
- Normal stop: flush and close storage before marking `Stopped`.

## Display design

M5 exposes display output for inspection only. Guest GPU acceleration stays
in M6.

- Add a display mode to `QemuBackendConfig`: `none` (default, headless) or
  `vnc` on `127.0.0.1` with an ephemeral or configured port.
- Use the device profile display size for the guest resolution where the
  machine type supports it.
- VNC binds only to loopback. Never expose a display port on a
  non-loopback address.
- Keep `-display none` as the default so the daemon and tests stay
  headless.
- Record the chosen display mode and port in diagnostics.

Machine type (provisional, pending spike, defaults in
`apps/cli/src/boot_config.rs`):

- x86_64: `q35` with virtio devices, or `pc` if `q35` breaks the image.
- aarch64: `virt`.

The exact device list (virtio-blk, etc.) is a research item confirmed
 during the spike. No goldfish-specific machine type or device is assumed.

## Boot detection design

Use a two-stage check:

1. **VM running**: QMP `query-status` returns `running` (already
   implemented in M3). This is not boot completion.
2. **Guest ready**: poll `sys.boot_completed` through ADB or a guest
   channel. `adb wait-for-device` only means ADB transport is available; it
   is not boot completion.

Design:

- Add a boot-detection helper that takes a timeout and a polling interval.
- Default timeout: 300 seconds. Make it configurable. Treat 0 or negative
  as "disabled" only when explicitly requested; default stays enabled.
- Stage A: wait for ADB transport (or guest channel) with its own short
  deadline.
- Stage B: poll `sys.boot_completed` until it equals `1` or the timeout
  expires.
- Fallback for images below API 28: check `dev.bootcomplete` when
  `sys.boot_completed` is unavailable.
- For Cuttlefish-style images that emit kernel markers, also watch the
  console for `VIRTUAL_DEVICE_BOOT_COMPLETED` and `VIRTUAL_DEVICE_BOOT_FAILED`.
- Guest transport: `ConsoleLogChannel` reads the serial console log file.
  It does not resolve guest properties, so completion comes from console
  markers only. ADB is not implemented yet.
- The CLI polls `VmController::status()` while detection runs, so a VM that
  exits early is reported as `Failed` with its exit code and backend detail
  instead of waiting for the full timeout.
- On timeout: mark the VM `Failed` with the last observed property value,
  recent console output, and exit status. Do not report `Running`.
- On `VIRTUAL_DEVICE_BOOT_FAILED`: mark `Failed` immediately.

Failure cases:

- QMP reports the VM stopped or exited: `Failed` with exit code and stderr
  tail.
- ADB transport never appears before the deadline: `Failed`.
- `sys.boot_completed` stays unset until the deadline: `Failed`.
- Console reports a boot failure marker: `Failed`.

## Type changes (planned)

`rustdroid-vm`:

- No new boot types. Boot inputs are supplied through `QemuBackendConfig`.
- `DisplayMode` lives in `rustdroid-qemu`.

`rustdroid-qemu`:

- `QemuBackendConfig` gains:
  - `machine: Option<String>` (already present)
  - `kernel: Option<PathBuf>`
  - `ramdisk: Option<PathBuf>`
  - `drives: Vec<DriveSpec>`
  - `display: DisplayMode`
  - `vcpu_count: u8`
  - `kernel_cmdline: Option<String>`
  - `serial_log: Option<PathBuf>`
- `build_qemu_args` gains parameters for kernel, ramdisk, drives, display,
  kernel command line, and serial log. It still rejects software emulation.

`rustdroid-storage`:

- New helpers: `create_qcow2_overlay`, `acquire_exclusive_lock`,
  `available_bytes`, `publish_file`.

`rustdroid-android`:

- New helper: `ImageMetadata::required_boot_roles()` and
  `has_required_boot_roles()`.

No change to `rustdroid-core` types unless a new error variant is needed.

## QEMU argument changes (planned)

`build_qemu_args` keeps the current safe defaults and adds:

- `-kernel <path>` when a kernel is provided.
- `-initrd <path>` when a ramdisk is provided.
- `-smp <n>` from the device profile.
- `-drive` entries for system (read-only), vendor (read-only), and userdata
  (writable overlay).
- `-serial file:<path>` when a console log is configured, so the guest
  serial console is written to that file. `-append` is emitted only when a
  kernel is present, because QEMU rejects it without `-kernel`.
- `-vnc 127.0.0.1:<display>` plus `-device VGA` when display mode is VNC,
  where `display = port - 5900` for a configured TCP port in `5900..=5999`;
  otherwise `-display none`.
- The system drive is pinned with `if=none` + `-device
  virtio-blk-pci,drive=rustdroid-drive-0,addr=0x1` so `boot_devices`
  `pci0000:00/0000:00:01.0` does not move when devices change.

The `if=virtio` form and read-only flags were confirmed with QEMU 11.2.0 on
x86_64.

## CLI boot command

`rustdroid boot --store <DIR> --image <ID> --device <NAME>` resolves the
imported image and device profile, checks host virtualization, creates or
reuses the qcow2 overlay, and starts one QEMU VM. Optional flags:

- `--vnc-port <PORT>`: loopback VNC TCP port for inspection, `5900..=5999`.
  Omit for headless.
- `--boot-timeout <SECONDS>`: boot detection timeout. Default 300.

The VM id is `boot-vm`. The serial console log path is
`<store>/data/<image_id>/boot-vm/console.log`. The command deletes a stale
console log before it starts QEMU, so an old marker cannot cause an instant
completed boot. The command then runs `detect_boot` on that log and stops
the VM.

Default kernel command line: `build_qemu_backend_config` always emits the
Android arguments `androidboot.hardware=ranchu qemu=1`,
`androidboot.console=<serial>`, and `androidboot.boot_devices=`
(`pci0000:00/0000:00:01.0` for both architectures, matching the pinned system
drive; aarch64 unverified). When a console log is configured it also emits
`console=ttyS0,115200n8 earlycon=uart8250,io,0x3f8` for x86_64 or
`console=ttyAMA0,115200n8 earlycon=pl011,0x9000000` for aarch64. Without a
console log, only the `console=`/`earlycon=` part is omitted. Default machine
types are `q35` for x86_64 and `virt` for aarch64. The default CPU model is
unset for x86_64 and `max` for aarch64, because the `virt` machine defaults to
a 32-bit CPU on older QEMU releases.

## Implementation steps

1. **Spike on real hardware (partially done)**: QEMU 11.2.0 and an Android 11
   x86_64 image are available on the Windows x64 host. The image prints kernel
   and `init` output with `earlycon`, but boot fails in `recovery` and no
   completion marker appears. aarch64 and the boot-completion property remain
   unverified.
2. Add boot-layout validation to `rustdroid-android` and tests. **Done.**
3. Add storage overlay, locking, and free-space helpers to
   `rustdroid-storage` and tests. **Done** (locking is not yet wired into the
   CLI boot path).
4. VM types: `rustdroid-vm` does not carry boot data; boot inputs are
   supplied through `QemuBackendConfig` (reverted after review).
5. Extend `rustdroid-qemu` config, arg builder, and backend. Add unit tests
   for every new argument rule. **Done.**
6. Add boot-detection helper with ADB/console polling and timeout. Test
   with a fake guest channel. **Done** (console channel only; ADB is not
   implemented).
7. Add the `rustdroid boot` command and the image-to-config mapping in
   `apps/cli`. **Done.**
8. Add an integration test that runs boot detection through the console
   channel with a real QEMU binary and skips cleanly when QEMU is missing.
   **Done** (x86_64 passes with QEMU 11.2.0; aarch64 fixture not run on this
   host).
9. Update docs: `ANDROID_IMAGES.md`, `STORAGE.md`, `VIRTUALIZATION.md`,
   `KNOWN_LIMITATIONS.md`, `CRATE_STRUCTURE.md`, `MILESTONES.md`. **Done.**
10. Write `M5_COMPLETION_REPORT.md`. **Done.**

## Test plan

Unit tests:

- Boot-layout validation accepts and rejects required roles.
- Overlay creation produces a valid qcow2 file and does not modify the base.
- Free-space check rejects when below threshold.
- Lock prevents a second writer.
- Arg builder includes kernel, ramdisk, drives, and display; rejects
  software emulation.
- Boot detector times out and reports the last property value.

Fake backend tests:

- Boot completes when the guest reports `sys.boot_completed=1`.
- Boot fails on timeout.
- Boot fails on `VIRTUAL_DEVICE_BOOT_FAILED`.
- VM exit during boot marks `Failed`.

Real hardware tests (gated):

- Console boot detection under real QEMU: implemented as
  `real_qemu_console_channel_detects_boot_when_host_is_available`. It skips
  when QEMU is missing or virtualization is unavailable. It boots a small
  committed Linux kernel and initramfs with `-kernel`, `-initrd`, and
  `-append` on x86_64 (`q35`, `console=ttyS0`) and aarch64 (`virt`,
  `console=ttyAMA0`, `-cpu max`). The initramfs `/init` writes
  `VIRTUAL_DEVICE_BOOT_COMPLETED` to the serial console. Fixtures are in
  `crates/rustdroid-qemu/tests/fixtures/boot/` with source and license notes
  in its `README.md`. On Windows x64 with QEMU 11.2.0 and WHPX, the x86_64
  fixture booted and was detected. The aarch64 fixture was not run on that
  host.
- One x86_64 host boots one Android 12 image to `sys.boot_completed=1`.
- User data persists across a stop and restart.
- Corrupt base image fails startup with a clear error.

## Exit criteria

1. All crates build, format, pass Clippy with warnings denied, and pass tests
   on Linux, Windows, and macOS CI; the run is recorded.
2. At least one real host boots one real Android image to a detected
   completed boot state.
3. User data persists across a normal restart on that host.
4. A corrupt base image fails startup with a clear error and leaves data
   unchanged.
5. No software CPU emulation is used; an unavailable accelerator never
   launches.
6. Display output is available for inspection when enabled, on loopback only.
7. Untested hosts and image layouts are listed as blocked, not supported.

## Risks and open questions

- The exact QEMU machine type and device list for Android 10-16 images is
  not yet confirmed. The spike must settle this.
- Android 13+ `init_boot` handling may require a second ramdisk argument.
- Whether a Windows QEMU build supports Unix sockets for QMP is still
  unverified (from M3).
- QEMU image locking behavior across platforms needs a real test.
- ADB may not be available in the guest image. Until ADB is added,
  console boot detection reads serial markers only and does not resolve
  `sys.boot_completed`.
- Display output may require a different machine type or device than the
  headless boot path.

## Next milestone after M5

M6: guest GPU backend, display transport, pacing, and scaling. M6 replaces
the inspection-only display from M5 with an accelerated path.