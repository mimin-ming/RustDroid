# Input System

Status: not implemented. Input work starts in M7 after display output exists in
M5/M6.

## Scope

`rustdroid-input` will map host input to guest input for:

- Keyboard, including modifier state and text input where the guest needs it.
- Mouse pointer motion, buttons, and scroll wheel.
- Single-touch touchscreen.
- Multi-touch with stable contact identifiers.
- Gamepads and controllers, including analog sticks, triggers, and buttons.

## Planned design

1. **Device events**: the desktop app captures host events and sends typed input
   events. The input crate validates ranges and normalizes coordinates.
2. **Display mapping**: touch and pointer coordinates are mapped through the
   same scaling and letterboxing transform used to draw the guest display. A
   change in window size or resolution must update that transform.
3. **Guest injection**: the VM backend injects events into QEMU. M7 will
   evaluate the available QMP input commands and virtual input devices, then
   pick a path that works with the verified M5/M6 display setup.
4. **Multi-touch**: each contact keeps an identifier from down to up. A release
   event is generated for all active contacts when capture is lost.
5. **Gamepad mapping**: a documented default mapping is applied, with a typed
   configuration for overrides. Disconnected devices release pressed inputs.
6. **Capture safety**: releasing keyboard capture or changing focus must not
   leave a modifier or button stuck in the guest. Host shortcuts need an
   explicit escape path.

## Error and edge behavior

- Unknown or out-of-range events are rejected at the input boundary.
- A dropped host connection releases active keys and touch contacts.
- Input is ignored when no VM is running or the display is not ready, with a
  clear state check rather than a queued backlog.
- Device disconnects are reported and do not crash the UI or daemon.
- Input events never contain raw shell commands or arbitrary QMP text.

## Verification requirements

M7 tests must cover key and modifier release, pointer scaling, simultaneous
multi-touch contacts, focus loss, device disconnect, and gamepad mapping. Tests
must use the running application and a real guest where a VM is required.

M1 has no input handling, capture, coordinate mapping, or guest injection.
