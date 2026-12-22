# Platform Support

Status: M3/M5. Host capability probes, `rustdroid doctor`, QEMU discovery, QMP
control, the VM lifecycle library API, and `rustdroid boot` exist. QEMU 11.2.0
with WHPX ran real x86_64 VMs on the Windows x64 host, including the real-QEMU
tests and one Android 11 boot attempt that did not complete. Other hosts are
unverified.

## Target matrix

| Host | Architecture | Required backend | Product target | M2 probe status | M3 QEMU status (2026-12-17) |
| --- | --- | --- | --- | --- | --- |
| Windows 10/11 | x86_64 | WHPX | Primary | Built and tested locally with Rust 1.100.1, `x86_64-pc-windows-gnu`. `doctor` reported `available`: `WHvGetCapability(HypervisorPresent)` returned `S_OK` with `HypervisorPresent = 1`. | Built and tested locally with the fake QEMU helper and QEMU 11.2.0. Real QEMU x86_64 lifecycle and console tests pass under WHPX. Android 11 boot attempt reaches `init` but does not complete. |
| Windows 10/11 | aarch64 | WHPX | Supported where the backend permits it | Not built or tested. | Blocked: no test host. |
| Linux | x86_64 | KVM | Primary | Probe implemented; not run on a real host (blocked: no Linux test host). CI workflow authored, not run on GitHub. | Code implemented (including Unix socket QMP and KVM proof path); not compiled or run locally. Blocked: no test host. |
| Linux | aarch64 | KVM | Supported | Probe implemented; not built or tested (blocked: no test host). | Blocked: no test host. |
| macOS | x86_64 (Intel) | Hypervisor.framework (HVF) | Supported | Probe implemented; not run on a real host (blocked: no macOS Intel test host). | Blocked: no test host. |
| macOS | aarch64 (Apple Silicon) | Hypervisor.framework (HVF) | Primary | Probe implemented; not run on a real host (blocked: no macOS Apple Silicon test host). | Blocked: no test host. |

"Target" means the product is designed for that host. It does not mean the host
has passed hardware verification. No entry in this table has passed a real VM
virtualization test yet.

## Architecture matching

RustDroid supports Android `arm64` and `x86_64` images only when the host
architecture and the native accelerator can run them. Cross-architecture guests
are not started with software CPU emulation. `rustdroid-vm` and
`rustdroid-qemu` return a clear compatibility error before launch for
unsupported host and guest combinations.

Windows ARM64 is explicitly "where supported". QEMU accelerator support for a
given guest architecture on that host must be verified on real hardware before
RustDroid lists it as supported.

## Backend mapping

The mapping below is implemented as data in `rustdroid-core` and used by the
QEMU backend:

| Host OS | Backend | QEMU accelerator name | QMP proof chain (M3, unverified on real QEMU) |
| --- | --- | --- | --- |
| Windows | Windows Hypervisor Platform | `whpx` | `query-accelerators`, then `query-accelerator` |
| Linux | Kernel-based Virtual Machine | `kvm` | `query-accelerators`, then `query-accelerator`, then `query-kvm` |
| macOS | Hypervisor.framework | `hvf` | `query-accelerators`, then `query-accelerator` |

If no query proves the expected accelerator, start fails closed. The mapping
does not prove that the backend is installed, enabled in firmware, permitted
for the process, or able to accelerate the selected guest. That proof requires
the M2 probes and real VM tests.

## Host prerequisites

Exact instructions will be finalized after real QEMU verification.

- **Windows x64**: WHPX must be enabled, and the host must expose the Windows
  Hypervisor Platform feature. Firmware virtualization must be enabled where
  required. Hyper-V and other hypervisor software can affect availability. A
  QEMU build with WHPX support is required for real VM control.
- **Linux x64 / ARM64**: the KVM kernel module must be available, `/dev/kvm`
  must exist, and the user running RustDroid must have read and write access to
  it. Container and virtual-machine hosts frequently hide KVM.
- **macOS**: the machine must expose Hypervisor.framework support and the
  signed application or binary must be permitted to use it. Entitlement and
  signing requirements must be verified on Intel and Apple Silicon hardware
  with the exact QEMU binary.

## Current diagnostics and capability checking

`rustdroid diagnostics` prints the host OS, architecture, build profile, CPU
count, and expected virtualization backend. It prints:

```text
Virtualization availability: not probed (run `rustdroid doctor`)
```

That command remains a build snapshot. `rustdroid doctor [--json]` runs the M2
probe and prints the backend, capability state, detail, checks, evidence, and
remediation. Exit codes are 0 when the required backend is available, 1 when
the probe ran and the backend is not available, and 2 for invalid usage or an
internal error.

M3 adds no production CLI command for VM control. The QEMU backend and
controller are library APIs covered by tests and a fake QEMU helper binary.

## Verification levels

Every platform statement must state which level was reached:

1. **Builds**: the target compiles.
2. **Automated tests pass**: unit and integration tests pass on that OS.
3. **Runtime smoke tested**: the real application starts and responds.
4. **Hardware verified**: the native backend accelerates a real VM on real
   hardware.

Windows x64 with the GNU toolchain has reached level 1, level 2, and level 3
(`rustdroid doctor` reported WHPX available; real QEMU 11.2.0 VMs started).
It has not reached level 4: no Android image has completed boot yet. Linux and
macOS are not run locally. CI is configured for Linux, Windows, and macOS
runners, but the workflow has not run yet. No platform has reached level 4.
