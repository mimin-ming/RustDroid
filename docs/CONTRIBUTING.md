# Contributing

RustDroid is developed milestone by milestone. Keep changes small, verifiable,
and tied to the current milestone or an approved bug fix.

## Workflow

1. Read [ARCHITECTURE.md](ARCHITECTURE.md),
   [CRATE_STRUCTURE.md](CRATE_STRUCTURE.md), and the current milestone plan.
2. State the smallest complete change that advances the milestone.
3. Preserve existing working behavior and unrelated files.
4. Implement and test the change through real interfaces where possible.
5. Run the smallest useful checks, then the workspace checks before completion.
6. Update the affected documentation in the same change.
7. Report what was implemented, tested, hardware-verified, skipped, or blocked.

Do not mark a milestone complete from compilation alone. Do not invent test
results or describe unimplemented features as working.

## Code rules

- Stable Rust only. Use the pinned workspace dependencies.
- Keep OS-specific code isolated as described in
  [CRATE_STRUCTURE.md](CRATE_STRUCTURE.md).
- Do not add a crate before its milestone starts. Do not add placeholder crates.
- Use typed configuration and explicit error types. User errors need a clear
  message; developer diagnostics need the cause and relevant values.
- Avoid `unwrap()` and `expect()` in production paths. Tests may use them with
  a clear message.
- Document every public item. Run `cargo fmt` and Clippy before finishing.
- Comments and identifiers must be in English. Keep sentences short and direct.

## Unsafe code

The workspace denies unsafe code. A platform FFI module may request a narrow
exception only with justification in review. Every unsafe block needs a
`// SAFETY:` comment that states the invariant that makes it sound. Never add a
crate-wide `#![allow(unsafe_code)]` or replace the workspace lint with `allow`.

## Dependency policy

- Check maintenance, license, target support, and minimum Rust version before
  adding a dependency.
- Pin direct versions exactly in the root `Cargo.toml` workspace table.
- Add the license to [LICENSING.md](LICENSING.md).
- Prefer a library the project already uses. Do not add a dependency for a
  trivial helper without a clear reason.
- Never commit credentials, tokens, signing keys, or private user data.

## Tests and evidence

- Unit tests cover local logic. Integration tests cover public interfaces and
  real files or processes.
- Fix the cause of a failure. Do not weaken or delete assertions to get a pass.
- A UI change is not verified until the running UI is exercised. A screenshot is
  extra evidence, not proof of interaction.
- Hardware virtualization results must name the host, backend, QEMU version, and
  date. Unavailable hardware is reported as skipped or blocked.
- Benchmarks need before-and-after measurements under the same conditions.

## Documentation and changes

Update the relevant document when a rule, boundary, error behavior, or support
claim changes. Record user-visible changes in `CHANGELOG.md`. Architectural
decisions that change dependency direction or safety rules need an entry in
[ARCHITECTURE.md](ARCHITECTURE.md) and should be reflected in the milestone plan.

Use clear commit messages that explain why the change exists. Keep secrets out
of commits. Do not run destructive Git operations on shared branches without
coordination.
