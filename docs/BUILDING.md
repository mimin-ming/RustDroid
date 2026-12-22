# Building

## Prerequisites

- Rust stable, minimum version 1.85. The M1 workspace was verified with Rust
  1.100.1.
- Cargo, included with Rust.
- `rustfmt` and `clippy` components for the full check command.
- Git Bash or another POSIX shell for `scripts/cargo.sh` on Windows.
- No QEMU or Android image is needed to build or to run the M3 tests. A real
  QEMU installation is needed only for real VM control; the gated test prints
  `SKIPPED` when no QEMU binary is found.

Install the `clippy` and `rustfmt` components for your active toolchain, for
example `rustup component add clippy rustfmt`. CI installs stable Rust with
those components. The repository has no toolchain override file, because
`channel = "stable"` can select the MSVC host triple on a Windows GNU machine
and trigger an unwanted toolchain download. `Cargo.lock` is committed so
dependency versions are reproducible.

## Standard commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-targets --all-features
cargo build --workspace --release

cargo run -p rustdroid-cli -- doctor
cargo run -p rustdroid-cli -- doctor --json
cargo run -p rustdroid-cli -- diagnostics
cargo run -p rustdroid-cli -- diagnostics --json
```

To see the example configuration load and validate, use
`CoreConfig::load_from_path` from a test or later CLI command. The example is at
`configs/rustdroid.example.toml`.

## Windows toolchains

Two Windows toolchains are possible:

- **MSVC** is the default on `windows-latest` in the CI workflow. Use it where
  the Visual Studio C++ build tools and Windows SDK are installed.
- **GNU** (`x86_64-pc-windows-gnu`) uses MinGW tools. The local M1 verification
  used this toolchain. Raw-dylib linking needs `dlltool.exe` and `gcc.exe` on
  `PATH`. The Rust toolchain includes them in its self-contained directory, but
  some Git Bash installations do not add that directory to `PATH`.

When `cargo` fails with `error calling dlltool 'dlltool.exe': program not found`,
run the wrapper from Git Bash:

```bash
./scripts/cargo.sh test --workspace --all-targets --all-features
```

The wrapper finds the active toolchain's host triple and prepends
`<sysroot>/lib/rustlib/<host>/bin/self-contained` to `PATH` when `dlltool` or
`gcc` is missing. On Linux, macOS, MSVC, or a correctly configured GNU
installation, it simply runs `cargo`.

To do the same manually in PowerShell for the GNU target:

```powershell
$sysroot = rustc --print sysroot
$host = (rustc -vV | Select-String '^host:').ToString().Split(' ')[1]
$env:PATH = "$sysroot\lib\rustlib\$host\bin\self-contained;$env:PATH"
cargo test --workspace --all-targets --all-features
```

## Local verification record

M3 results on Windows x64 with Rust 1.100.1 GNU (2026-12-17): all four
commands above passed and the test run passed 71 tests. That run skipped the
gated real-QEMU test because no QEMU binary was installed. On 2026-12-22,
with QEMU 11.2.0 installed, the x86_64 real-QEMU tests passed under WHPX. See
[M3_COMPLETION_REPORT.md](reports/M3_COMPLETION_REPORT.md).

M1 results on Windows x64 with Rust 1.100.1 GNU:

- `scripts/cargo.sh fmt --all --check` passed.
- `scripts/cargo.sh clippy --workspace --all-targets --all-features -- -D warnings`
  passed.
- `scripts/cargo.sh test --workspace --all-targets --all-features` passed 25
  tests.
- `scripts/cargo.sh build --workspace --release` passed.
- `rustdroid diagnostics` and `rustdroid diagnostics --json` printed the host
  snapshot and the "not probed" virtualization notice.

M2 results on the same host:

- Formatting, Clippy with warnings denied, 40 tests, and the release build
  passed.
- `rustdroid doctor` reported `Status: available` through `WHvGetCapability`
  and exited with code 0. `doctor --json` returned the same data as JSON.

No Linux, macOS, Windows ARM64, or MSVC build was run locally. CI is defined in
`.github/workflows/ci.yml` for Ubuntu, Windows, and macOS, but it has not been
executed on GitHub yet.

## Common problems

- **`dlltool.exe` not found on Windows GNU**: use `./scripts/cargo.sh` or add
  the self-contained toolchain directory to `PATH` as shown above.
- **Missing `clippy` or `rustfmt`**: run `rustup component add clippy rustfmt`.
- **Lockfile update needed**: `cargo update` changes `Cargo.lock`; review the
  diff and keep direct versions pinned in `Cargo.toml`.
