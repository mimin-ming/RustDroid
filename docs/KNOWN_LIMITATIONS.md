# Known Limitations

Status: M3/M5, updated 2026-12-22.

## Product scope not yet implemented

- **Real QEMU verified on Windows x64 only.** QEMU 11.2.0 with WHPX passed
  the real-QEMU lifecycle and console boot tests on Windows x64. Linux, macOS,
  Windows ARM64, and aarch64 guests are unverified. See
  [M3_COMPLETION_REPORT.md](reports/M3_COMPLETION_REPORT.md).
- **`rustdroid boot` exists but no Android boot completes.** M5 has a boot
  command, boot-layout validation, a qcow2 overlay helper, extended QEMU args,
  and console boot detection. An Android 11 x86_64 image prints kernel and
  `init` logs with `earlycon`, but boot fails in `recovery` and times out.
- **Boot overlay locking is not wired into the CLI.** Two `rustdroid boot`
  runs with the same VM id can race on the same overlay and console log.
- **No graphics, input, ADB, networking, audio, peripherals, or shared folders.**
- **No desktop UI, daemon, IPC server, or device manager.**
- **No packaging, installer, upgrade, or uninstall flow.**
- **No benchmarks or performance results.**
- **`rustdroid-plugin` is deferred.** It will not be created until plugin
  requirements are defined.

## Platform verification gaps

- Only Windows x86_64 with the GNU toolchain was built and tested locally.
  The local `rustdroid doctor` run reported WHPX available through
  `WHvGetCapability`. Real QEMU 11.2.0 VMs were started under WHPX for the
  x86_64 tests and one Android 11 attempt.
- Linux KVM and macOS Hypervisor.framework probe and QEMU code paths were not
  compiled or run on real hosts. Their verification is blocked until test hosts
  are available. The Unix domain socket QMP transport has no local test result.
- The CI workflow for Linux, Windows, and macOS is written but has not been run
  on GitHub.
- Linux x64/ARM64, macOS Intel/Apple Silicon, Windows ARM64, and the Windows
  MSVC toolchain are not verified.
- The real-QEMU test passed on the local Windows x64 host with QEMU 11.2.0
  and WHPX. Linux, macOS, and Windows ARM64 real-QEMU tests have not run.
- Windows ARM64 guest support is unproven and must remain "where supported"
  until tested with a real QEMU build and the native backend.

## M3 QEMU integration limitations

- **Provisional minimum QEMU version.** `MINIMUM_QEMU_VERSION` is `6.2.0`.
  It was verified with QEMU 11.2.0 on Windows x64; older builds and other
  platforms are unverified.
- **Accelerator proof verified on WHPX only.** `query-accelerators`,
  `query-accelerator`, and `query-kvm` response shapes are tested against the
  fake helper. The WHPX chain passed on QEMU 11.2.0; KVM and HVF remain
  unverified.
- **Windows QMP transport.** Windows uses loopback TCP `127.0.0.1` with an
  ephemeral port; this passed with QEMU 11.2.0. Whether a Windows QEMU build
  supports a Unix socket was not tested. Unix builds use a Unix socket in the
  private runtime directory; socket file permissions were not verified on a
  Unix host.
- **Process-tree cleanup is scoped.** Windows Job Objects with kill-on-close
  and Unix process groups are implemented in `rustdroid-platform`, and the fake
  helper test verifies that a spawned child dies. A process that escapes its
  group or job, or a RustDroid hard kill, can still leave descendants or
  runtime files behind.
- **No background supervisor.** Unexpected exit is detected when `status()` or
  `stop()` runs, not by a watcher task. Callers get no push notification.
- **QMP events are diagnostics only.** Events are recorded while waiting for
  command responses, with a 64-entry limit. They do not trigger lifecycle
  changes, and continuous event reading between commands is not implemented.
- **Stop uses QMP `quit` only.** There is no guest ACPI shutdown flow in M3.
- **Runtime directory after a hard crash.** The `tempfile` runtime directory is
  removed on stop and failure paths. A hard kill of the RustDroid process leaves
  the directory behind.
- **QEMU stderr on a boot timeout needs debug logging.** On early VM exit the
  `Failed` detail includes the QEMU stderr tail. On a boot timeout the VM is
  still running, so the CLI does not print stderr; run with `--log-level debug`
  to see QEMU stderr chunks.
- **No completed Android boot yet.** The real-QEMU lifecycle test uses a
  minimal paused machine with no disk. The console boot test boots a committed
  Linux kernel and initramfs fixture with `-kernel`, `-initrd`, and `-append`.
  The fixture `/init` writes the completion marker to the serial console. The
  x86_64 fixture passed under QEMU 11.2.0 (WHPX) on Windows x64. The aarch64
  fixture was not run on that host. A manual Android 11 x86_64 attempt printed
  kernel and `init` logs with `earlycon`, then failed in `recovery` and did not
  complete boot. With `androidboot.force_normal_boot=1`, `init` skipped
  `recovery`, found no fstab for first-stage mount, could not run
  `/system/bin/init`, and rebooted.

## M2 probe limitations

- **macOS entitlement inspection.** The probe records the `hv_vm_create`
  return code (`HV_DENIED` indicates a missing hypervisor entitlement or bad
  signature), but it does not inspect the code signature or entitlements
  directly. The QEMU process has different signing rules from the CLI and is
  still unverified.
- **Windows firmware flag.** On the local verification host, the firmware API
  returned false while the WHPX API reported a running hypervisor. The
  firmware check is shown as `unknown` in that case, and the WHPX API result is
  used.
- **Linux `kvm` device checks.** The probe does not distinguish every container
  or security-module denial mechanism. It maps the open and ioctl errors it
  receives and records the OS error codes.
- **No VM creation in the probe.** M2 proves only that the host exposes the
  required backend API.

## M1 code limitations

- **File logging does not rotate.** `tracing-appender` is configured with
  `never`; long-running processes need rotation or size limits before release.
- **One global logger per process.** `init_logging` fails if a subscriber is
  already installed. Tests that need logging must account for this.
- **No configuration reload.** Configuration is loaded on demand; no watcher or
  live reload exists.
- **No CLI command loads a config file yet.** Config parsing is a library API
  covered by tests and the example file. The CLI currently uses its default
  logging settings and `--log-level`.
- **Diagnostics do not write support bundles.** Output goes to standard output
  in text or JSON form.
- **No log redaction.** Callers must keep secrets out of log records.
- **No explicit dependency-boundary check.** The graph is audited by review.
  CI must add an allow-list check as more crates appear.
- **Direct dependency license data is recorded, but transitive licenses and
  security advisories are not yet audited.**
- **Build wrapper requirement.** On some Windows GNU setups, plain `cargo`
  fails until `dlltool` is on `PATH`. Use `./scripts/cargo.sh` or follow
  [BUILDING.md](BUILDING.md).

## Documentation and planning

- M4 onward are plans only. Their API sketches are design intent and may change
  after real-hardware experiments.
- The supported image layouts, graphics backend, disk format, and macOS signing
  requirements are deliberately undecided.
