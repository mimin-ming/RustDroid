# Storage

Status: M4/M5 helpers implemented. Managed storage roots, path safety, atomic
publishing, SHA-256 integrity, free-space checks, exclusive file locking, and
a qcow2 overlay creator are implemented and tested. Real QEMU image locking
and overlay behavior remain unverified on hardware.

## M5 overlay support

- `create_qcow2_overlay(base, overlay)` writes a minimal qcow2 v3 image that
  uses `base` as its backing file. It writes to a temporary path first and
  publishes only after initialization succeeds. The base file is only read.
- `available_bytes`, `acquire_exclusive_lock`, and `publish_file` support
  free-space checks, one-writer locking, and atomic publishing.
- A qcow2 overlay per VM keeps the base userdata read-only and preserves user
  data across normal restarts.

## Planned structure

Each VM will use a validated `VmId` as its directory name under a per-user
RustDroid data directory. Paths are derived from the validated identifier and
fixed subdirectory names, never from unchecked user text.

The planned split is:

- **Base image**: read-only verified Android image data. It is never modified
  by a running VM.
- **Writable user data**: a per-VM disk overlay or data image that persists
  across normal restarts.
- **Metadata**: small typed records with sizes, checksums, and format versions.
  Metadata writes use a temporary file and atomic replacement where the host
  supports it.
- **Runtime files**: sockets, locks, and logs in a separate per-VM runtime
  location. They are not user data and can be cleaned after a crash.

The disk format (raw, qcow2, or another format) is not selected in M1. M4/M5
must evaluate QEMU support, snapshot needs, host platform behavior, and
recovery from interrupted writes.

## Integrity and safety rules

1. One writer per writable disk. Acquire an exclusive OS lock before opening a
   disk for a VM. A second start attempt fails with a clear "already in use"
   error.
2. Validate every path before use. Reject traversal, unexpected symlinks, and
   paths outside the VM directory.
3. Check declared sizes and available host space before creating or growing a
   disk. Report actual and required space.
4. Verify image checksums before first use. Do not silently repair a corrupt
   disk.
5. Handle interrupted creation: write to a temporary path and publish only
   after the disk is initialized.
6. On normal shutdown, flush and close storage before marking the VM `Stopped`.
   On crash, report that a recovery check may be needed.
7. Snapshots, cloning, compaction, and import/export are M11 or later and need
   their own compatibility and rollback rules.

## Error behavior

| Condition | Required behavior |
| --- | --- |
| Disk path escapes the VM directory | Reject before opening any file. |
| Disk is locked by another process | Reject start and name the lock holder if known. |
| Not enough free space | Fail before creating or growing the disk; show sizes. |
| Corrupt or truncated disk | Report the file and reason; do not auto-repair. |
| Image checksum mismatch | Reject the file and keep existing data unchanged. |
| Metadata parse failure | Fail closed; do not guess defaults that could destroy data. |

M1 contains no disk, lock, image, or snapshot code. Configuration files are
read-only input and are covered by [SECURITY.md](SECURITY.md).
