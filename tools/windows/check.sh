#!/usr/bin/env bash
# Type check (or clippy) Rimba for Windows from Linux, with no Microsoft SDK and no Windows CEF:
#   toolbox run -c rimba-dev tools/windows/check.sh [check|clippy]
# It proves the Rust code compiles for x86_64-pc-windows-msvc, not that it links or runs: the C
# parts (SQLite, ring) are not compiled, and CEF's wrapper and library are left out.
# Needs `rustup target add x86_64-pc-windows-msvc`.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/../.."
target=x86_64-pc-windows-msvc
# A folder of its own: the stub objects must never reach a real Windows build.
export CARGO_TARGET_DIR="$PWD/target/windows-check"
export CC_x86_64_pc_windows_msvc="$here/no-cc.sh" CXX_x86_64_pc_windows_msvc="$here/no-cc.sh" \
  AR_x86_64_pc_windows_msvc="$here/no-cc.sh"
lints=(); [ "${1:-check}" = clippy ] && lints=(-- -D warnings)
# The `cef_dll_wrapper` table replaces cef-dll-sys' build script (CMake, a Windows CEF).
cargo "${1:-check}" --target "$target" -p rimba -p rimba-store -p rimba-adblock --all-targets \
  --config "target.$target.cef_dll_wrapper.rustc-link-lib=['libcef']" "${lints[@]}"
