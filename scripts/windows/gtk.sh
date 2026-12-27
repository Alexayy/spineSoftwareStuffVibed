#!/usr/bin/env bash
# Run from the MSYS2 UCRT64 shell, including on a GitHub-hosted Windows runner.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ ${MSYSTEM:-} != UCRT64 || ${MINGW_PREFIX:-} != /ucrt64 ]]; then
    echo 'Open the MSYS2 UCRT64 shell before running this script.' >&2
    exit 1
fi
export PATH="/ucrt64/bin:/usr/bin:$PATH"
export CARGO_TARGET_DIR
CARGO_TARGET_DIR=$(cygpath -m "$PWD/target/windows-gtk-build")
export CARGO_PROFILE_RELEASE_STRIP=debuginfo
export GSK_RENDERER=cairo LUMA_RENDERER=cpu
rustc -vV
rustc -vV | tr -d '\r' | grep -qx 'host: x86_64-pc-windows-gnu'
pkg-config --atleast-version=4.10 gtk4
pkg-config --modversion gtk4
python scripts/windows/gtk-package.py --self-test
cargo build --locked --release -p luma-studio -p luma-automation -p luma-bridge
cargo build --locked --release -p luma-runtime --examples
cargo test --locked --release -p luma-studio tests::authoring
pacman -Q >target/windows-gtk-build/msys2-packages.txt
python scripts/windows/gtk-package.py --prefix "$(cygpath -m "$MINGW_PREFIX")"
