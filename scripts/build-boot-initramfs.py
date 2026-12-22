#!/usr/bin/env python3
"""Build a deterministic boot-test initramfs from an Alpine minirootfs archive.

Usage:
    python scripts/build-boot-initramfs.py <arch> <minirootfs.tar.gz> <output.cpio.gz>
"""

import gzip
import hashlib
import sys
import tarfile

INIT = (
    b"#!/bin/busybox sh\n"
    b"/bin/busybox mkdir -p /dev /proc /sys\n"
    b"/bin/busybox mount -t devtmpfs devtmpfs /dev 2>/dev/null\n"
    b"/bin/busybox mount -t proc proc /proc 2>/dev/null\n"
    b'echo "VIRTUAL_DEVICE_BOOT_COMPLETED" > /dev/console\n'
    b"while true; do /bin/busybox sleep 3600; done\n"
)

ARCHES = ("x86_64", "aarch64")


def align4(size):
    return (size + 3) & ~3


def pad4(blob):
    return blob + b"\0" * (-len(blob) % 4)


def newc_entry(ino, name, mode, data=b""):
    name_bytes = name.encode("ascii") + b"\0"
    nlink = 2 if mode == 0o040755 else 1
    values = (ino, mode, 0, 0, nlink, 0, len(data), 0, 0, 0, 0, len(name_bytes), 0)
    header = b"070701" + b"".join(f"{value:08x}".encode("ascii") for value in values)
    # The kernel aligns (110-byte header + name) together, then file data.
    return pad4(header + name_bytes) + pad4(data)


def check_newc(blob):
    """Walk the archive like the kernel does and reject bad alignment."""
    offset = 0
    while True:
        header = blob[offset:offset + 110]
        if len(header) != 110 or header[:6] != b"070701":
            raise ValueError(f"bad newc header at offset {offset}")
        filesize = int(header[54:62], 16)
        namesize = int(header[94:102], 16)
        name = blob[offset + 110:offset + 110 + namesize]
        if len(name) != namesize or not name.endswith(b"\0"):
            raise ValueError(f"bad entry name at offset {offset}")
        offset += align4(110 + namesize)
        if offset + filesize > len(blob):
            raise ValueError(f"entry {name!r} overruns the archive")
        offset += align4(filesize)
        if name == b"TRAILER!!!\0":
            if offset != len(blob):
                raise ValueError("trailing data after the cpio trailer")
            return


def read_members(minirootfs, wanted):
    wanted = set(wanted)
    found = {}
    with tarfile.open(minirootfs, "r:*") as tar:
        for member in tar:
            if not member.isfile():
                continue
            name = member.name.removeprefix("./")
            if name in wanted and name not in found:
                found[name] = tar.extractfile(member).read()
            if len(found) == len(wanted):
                return found
    missing = [name for name in wanted if name not in found]
    raise ValueError(f"missing from archive: {', '.join(sorted(missing))}")


def build(arch, minirootfs):
    loader_name = f"lib/ld-musl-{arch}.so.1"
    files = read_members(minirootfs, ("bin/busybox", loader_name))

    entries = [
        ("dev", 0o040755, b""),
        ("proc", 0o040755, b""),
        ("sys", 0o040755, b""),
        ("bin", 0o040755, b""),
        ("lib", 0o040755, b""),
        ("init", 0o100755, INIT),
        ("bin/busybox", 0o100755, files["bin/busybox"]),
        (loader_name, 0o100755, files[loader_name]),
        (f"lib/libc.musl-{arch}.so.1", 0o120777, f"ld-musl-{arch}.so.1".encode("ascii")),
        ("TRAILER!!!", 0o000000, b""),
    ]
    blob = b"".join(
        newc_entry(index + 1, name, mode, data)
        for index, (name, mode, data) in enumerate(entries)
    )
    check_newc(blob)
    return gzip.compress(blob, compresslevel=9, mtime=0)


def main(argv):
    if len(argv) != 4 or argv[1] not in ARCHES:
        print(f"usage: {argv[0]} {{{'|'.join(ARCHES)}}} <minirootfs.tar.gz> <output.cpio.gz>", file=sys.stderr)
        return 2
    arch, minirootfs, output = argv[1:]
    archive = build(arch, minirootfs)
    with open(output, "wb") as file:
        file.write(archive)
    print(f"{output}  {len(archive)} bytes  sha256 {hashlib.sha256(archive).hexdigest()}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
