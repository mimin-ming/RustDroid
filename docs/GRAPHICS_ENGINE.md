# Graphics Engine

Status: not implemented. Graphics work starts in M6 after Android boot (M5) is
validated.

## Separation of concerns

RustDroid has two graphics paths that must not be mixed:

1. **Host UI path**: the desktop application uses `egui`/`eframe` for its
   interface and `wgpu` for host-side rendering where appropriate. This path
   draws the dashboard, device lists, settings, and the host window around the
   Android display. It lives in `apps/desktop`.
2. **Guest GPU path**: Android graphics acceleration is a separate capability
   in `rustdroid-graphics`. It manages the virtual GPU device, the display
   transport, guest buffers, and presentation to the host UI. It must not depend
   on `egui` or desktop controls.

The host UI can show a software-rendered display when guest acceleration is not
available, but it must label the actual state. A configured option is not proof
that a GPU backend is active.

## Candidate technologies

M6 will evaluate these candidates with real Android images and supported QEMU
builds. None is selected or claimed supported yet:

- VirtIO-GPU with a virtio-gpu display device.
- VirGL for OpenGL passthrough.
- Android guest graphics integrations such as ANGLE, if the chosen image and
  QEMU stack support them.

Selection criteria are application compatibility, stability, measured frame
time and host CPU cost, number of frame copies, platform coverage, and
maintenance. The chosen backend and its limitations must be recorded in this
document when M6 produces measurements.

## Planned controls

- Configurable display resolution per device profile, with host scaling.
- Frame pacing tied to display presentation, not a busy loop.
- Configurable FPS limit with a documented default.
- Minimal copies between guest buffers, the GPU path, and the host surface.
- Explicit backend selection and verification through QEMU and guest state.
- Clear error when GPU initialization fails. Do not hide the failure behind a
  silent switch to another path.

## Verification requirements

M6 must prove:

1. Which device and driver the guest sees.
2. Which host backend is actually active, using QMP, logs, or guest queries.
3. That rendered frames reach the real desktop window.
4. Frame pacing and FPS limits with measured frame intervals.
5. Resolution scaling without input-coordinate drift.
6. Behavior when initializing the selected GPU backend fails.

M1 has no display transport, renderer, frame pacing, or GPU code. The
`rustdroid-core` diagnostics report does not check GPU support.
