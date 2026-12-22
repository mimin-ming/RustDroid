# Networking

Status: not implemented. Network and ADB work starts in M8.

## Defaults

- Use QEMU user-mode networking for the guest unless a later milestone
  explicitly adds another mode.
- Do not create a host bridge or attach the guest to the host LAN by default.
- Do not accept inbound connections by default. Port forwarding is explicit,
  per VM, and validated.
- Expose ADB only on loopback (`127.0.0.1` or `::1`). Never bind ADB to
  `0.0.0.0` by default. Ports must be validated and conflicts reported.
- Expose QMP and other management endpoints only through private local
  endpoints with restricted access. They are never public network services.

## Planned M8 work

`rustdroid-network` will own network configuration, loopback binding policy,
port allocation and forwarding rules. `rustdroid-adb` will own the ADB client,
APK installation, file transfer, and clipboard transport. Neither crate exists
yet.

The design will include:

1. Typed network settings with explicit enable/disable defaults.
2. A loopback-only ADB endpoint per running VM, or a clearly reported conflict
   or disabled state. ADB authentication keys stay in user-owned files with
   appropriate permissions.
3. Validated TCP and UDP forwarding rules with optional bind address. A rule
   that requests a non-loopback bind address requires an explicit opt-in and a
   warning in the UI and logs.
4. Deterministic cleanup of forwarded ports and sockets when a VM stops or
   crashes.
5. Error messages for port in use, permission denied, unsupported protocol, and
   guest unreachable.

## Security constraints

- No UPnP, NAT traversal, or automatic LAN discovery in the default profile.
- Never pass user-controlled text to a shell. Build QEMU arguments and ADB
  commands as argument lists.
- Treat clipboard data and transferred files as untrusted input. Enforce size
  limits and validate paths before writing to the host or guest.
- Log binding decisions, not authentication secrets.

## Verification requirements

M8 tests must show that ADB is unreachable from another interface by default,
that port conflicts fail clearly, that stopping a VM frees its ports, and that
APK installation and file transfer work through the real ADB interface. Hosted
CI runners may lack guest networking, so any network test that needs a VM must
also state whether it ran on real hardware.

M1 has no sockets, QEMU networking, ADB, port forwarding, or firewall logic.
