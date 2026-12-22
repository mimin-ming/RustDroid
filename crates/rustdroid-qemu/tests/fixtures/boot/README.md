# Real-QEMU boot fixtures

These files let the gated real-QEMU console boot test boot a Linux kernel and
a small initramfs on x86_64 and aarch64. The test passes them to QEMU with
`-kernel`, `-initrd`, and `-append`. They are test fixtures only. They are not
Android images.

The x86_64 fixtures were run under QEMU 11.2.0 with WHPX on a Windows x64 host.
The kernel booted the initramfs and `/init` wrote `VIRTUAL_DEVICE_BOOT_COMPLETED`
to the serial console. The aarch64 fixtures were not run on that host, because
WHPX on x86_64 cannot run an aarch64 guest.

## Contents

| Path | Format | Source |
| --- | --- | --- |
| `x86_64/vmlinuz` | Plain x86 bzImage (5.15.166-0-virt) | Alpine Linux 3.17 `x86_64/netboot/vmlinuz-virt` |
| `aarch64/vmlinuz` | Gzip-compressed arm64 Image (5.15.166-0-lts) | Alpine Linux 3.17 `aarch64/netboot/vmlinuz-lts` |
| `x86_64/initramfs.cpio.gz` | Gzip-compressed newc cpio | Built from Alpine minirootfs 3.20.9 (`bin/busybox`, `lib/ld-musl-x86_64.so.1`) and the `/init` script below |
| `aarch64/initramfs.cpio.gz` | Gzip-compressed newc cpio | Built from Alpine minirootfs 3.20.9 (`bin/busybox`, `lib/ld-musl-aarch64.so.1`) and the `/init` script below |

Download URLs:

- `https://dl-cdn.alpinelinux.org/alpine/v3.17/releases/x86_64/netboot/vmlinuz-virt`
- `https://dl-cdn.alpinelinux.org/alpine/v3.17/releases/aarch64/netboot/vmlinuz-lts`
- `https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/x86_64/alpine-minirootfs-3.20.9-x86_64.tar.gz`
- `https://dl-cdn.alpinelinux.org/alpine/v3.20/releases/aarch64/alpine-minirootfs-3.20.9-aarch64.tar.gz`

SHA-256 checksums:

```text
701ff3e9f1a29d149ed8cc4dc7d22d4788402f188e71798f88957d1a7f1d8c86  x86_64/vmlinuz
ff893c3c4085a0c8b4a88c53b6aa922b7255203ee851196a3dc0be6e69b87f19  aarch64/vmlinuz
9c7d7a148bd758ecdd08c38e181623cd91c96a47e62e88a9e72256201957d35b  x86_64/initramfs.cpio.gz
d491fa00f36a76c52ddbea6beaa83a46db93296139c4513ac0c03ceab6ea1b7e  aarch64/initramfs.cpio.gz
ad094d86f5ae5189d4236524e8ebe042c42b3d4d8555825664cea34e103886ff  alpine-minirootfs-3.20.9-x86_64.tar.gz
7e8b4adbf33b1363b90b50e614bbe7bf3d2c8863f9f1718cbc65a883b27c2f43  alpine-minirootfs-3.20.9-aarch64.tar.gz
```

## Initramfs `/init`

The initramfs contains the BusyBox binary, its musl dynamic loader, the
`libc.musl-<arch>.so.1` symlink, and this `/init` script:

```sh
#!/bin/busybox sh
/bin/busybox mkdir -p /dev /proc /sys
/bin/busybox mount -t devtmpfs devtmpfs /dev 2>/dev/null
/bin/busybox mount -t proc proc /proc 2>/dev/null
echo "VIRTUAL_DEVICE_BOOT_COMPLETED" > /dev/console
while true; do /bin/busybox sleep 3600; done
```

The kernel boots the initramfs as the root file system and runs `/init`. The
script writes the boot completion marker to the serial console. QEMU sends
that console to the file given by `-serial file:<path>`. The loop keeps the
guest alive until the test stops QEMU.

## License notes

This is an engineering record, not legal advice.

- **Linux kernel** (`vmlinuz`): GPL-2.0-only. The Alpine Linux kernel packages
  add patches under the same license. Upstream source:
  `https://git.kernel.org/pub/scm/linux/kernel/git/stable/linux.git`. Alpine
  packaging and patches: `https://git.alpinelinux.org/aports/tree/main/linux-lts`
  and `https://git.alpinelinux.org/aports/tree/community/linux-virt`. The
  Alpine release files are at
  `https://dl-cdn.alpinelinux.org/alpine/v3.17/releases/`.
- **BusyBox** (`bin/busybox`, version 1.36.1): GPL-2.0-only. Source:
  `https://busybox.net/downloads/`. Alpine package:
  `https://git.alpinelinux.org/aports/tree/main/busybox`.
- **musl libc** (`lib/ld-musl-<arch>.so.1`): MIT. Source:
  `https://musl.libc.org/`. Alpine package:
  `https://git.alpinelinux.org/aports/tree/main/musl`.
- **Initramfs cpio archive**: contains only the BusyBox binary, the musl
  loader, the symlink, and the `/init` script above. The `/init` script was
  written for this repository and is covered by the repository MIT license.

The binaries are committed unchanged for tests. Their source is available at
the URLs above. If a distribution package is built from this repository,
review these obligations before shipping the fixtures.

## Regeneration

Run these steps from the repository root:

1. Create a temporary folder outside the repository (for example,
   `/tmp/rustdroid-fixtures`) and place the four downloaded Alpine files there.
   Check their SHA-256 sums against the list above. Keep the minirootfs
   `.tar.gz` files packed; do not extract them.

2. Copy each downloaded kernel to its fixture path:

   ```sh
   cp /tmp/rustdroid-fixtures/vmlinuz-virt crates/rustdroid-qemu/tests/fixtures/boot/x86_64/vmlinuz
   cp /tmp/rustdroid-fixtures/vmlinuz-lts crates/rustdroid-qemu/tests/fixtures/boot/aarch64/vmlinuz
   ```

3. Build and gzip each initramfs with `scripts/build-boot-initramfs.py`.
   The script reads `bin/busybox` and `lib/ld-musl-<arch>.so.1` from the
   minirootfs archive, adds `/init` and the `libc.musl-<arch>.so.1` symlink,
   checks alignment, and uses fixed metadata so the output matches the SHA-256
   checksums above:

   ```sh
   python scripts/build-boot-initramfs.py x86_64 /tmp/rustdroid-fixtures/alpine-minirootfs-3.20.9-x86_64.tar.gz crates/rustdroid-qemu/tests/fixtures/boot/x86_64/initramfs.cpio.gz
   python scripts/build-boot-initramfs.py aarch64 /tmp/rustdroid-fixtures/alpine-minirootfs-3.20.9-aarch64.tar.gz crates/rustdroid-qemu/tests/fixtures/boot/aarch64/initramfs.cpio.gz
   ```
