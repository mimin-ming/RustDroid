# Roadmap

RustDroid is built in milestones. Each milestone ends with a written report
that separates implemented, tested, hardware-verified, partial, planned, and
blocked work. Future dates are deliberately not promised.

## Phase 1: Trusted foundation (M1-M3)

- **M1 Workspace and infrastructure** - done locally on Windows x64. Shared
  types, errors, strict configuration, logging, diagnostics, tests, CI file and
  documentation.
- **M2 Hardware detection** - implemented and tested locally on Windows x64.
  Detect CPU architecture, virtualization capability, required backend, and
  permission problems on Windows, Linux, and macOS. Produce actionable
  compatibility reports. Linux KVM and macOS HVF verification is still blocked.
- **M3 QEMU integration** - next. Find QEMU, verify its version, supervise
  its process, speak QMP over a restricted local endpoint, and control VM start,
  stop, pause, resume, and crash handling. Refuse software acceleration.

Exit condition for this phase: a human can run a diagnostic command that
explains whether the host can accelerate a VM, and a test harness can start,
query, pause, resume, stop, and recover a QEMU process with the native backend.
The host and guest architecture must match what the backend can run.

## Phase 2: Genuine Android boot (M4-M5)

- Import and verify user-provided or official Android images.
- Manage Android 10 through 16 images and `arm64` / `x86_64` profiles.
- Create persistent storage, boot a real Android image, expose display output,
  detect boot completion, and keep data across restarts.

Exit condition: a real Android image boots to a detected completed boot state
on at least one verified hardware-backed host, with documented limits for each
other host.

## Phase 3: Interaction and connectivity (M6-M9)

- M6: verified guest graphics acceleration, frame pacing, FPS limits, scaling.
- M7: keyboard, mouse, touchscreen, multi-touch, gamepad.
- M8: ADB, APK installation, file transfer, clipboard, networking, audio.
- M9: camera, GPS, battery, sensors, shared folders.

Exit condition: common applications can be installed and used, input and
display are responsive, and management interfaces are loopback-only by default.

## Phase 4: Product experience (M10-M11)

- Desktop dashboard, device manager, image manager, settings, performance
  monitor, and ADB console.
- Device presets, custom configurations, cloning, import, and export.

Exit condition: desktop tasks use the real daemon and VM interfaces, and UI
workflows are tested by interacting with the running application.

## Phase 5: Hardening (M12-M13)

- Profiling before optimization for CPU, memory, graphics, storage I/O,
  startup, and scheduling.
- Long-running, recovery, storage integrity, multi-instance, and regression
  tests.

Exit condition: measured before-and-after results and repeatable stability
evidence on supported hosts.

## Phase 6: Release (M14-M15)

- Windows, Linux, and macOS packaging with upgrade and uninstall behavior.
- Compatibility, security, licensing, and benchmark audits.
- Final documentation and release candidate.

Exit condition: every release claim has evidence, and untested platform features
are listed as limitations instead of supported features.

## Near-term detail

- [M2 hardware detection plan](plans/M2_HARDWARE_DETECTION.md)
- [M3 QEMU integration plan](plans/M3_QEMU_INTEGRATION.md)
- [M1 completion report](reports/M1_COMPLETION_REPORT.md)
