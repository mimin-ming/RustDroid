#!/usr/bin/env bash
# Run Cargo with the current Rust target's self-contained tools on PATH.
#
# The x86_64-pc-windows-gnu target uses dlltool and gcc from the toolchain's
# self-contained directory. Some Git Bash installations do not add that
# directory to PATH, so raw-dylib linking fails before RustDroid is compiled.
# This wrapper adds the directory only when the tools are missing.
set -euo pipefail

if command -v rustc >/dev/null 2>&1; then
    sysroot="$(rustc --print sysroot)"
    if command -v cygpath >/dev/null 2>&1; then
        sysroot="$(cygpath -u "$sysroot")"
    fi
    host="$(rustc -vV | awk '/^host: / { print $2 }')"
    tools_dir="$sysroot/lib/rustlib/$host/bin/self-contained"

    if [ -d "$tools_dir" ]; then
        if ! command -v dlltool >/dev/null 2>&1 || ! command -v gcc >/dev/null 2>&1; then
            export PATH="$tools_dir:$PATH"
        fi
    fi
fi

exec cargo "$@"
