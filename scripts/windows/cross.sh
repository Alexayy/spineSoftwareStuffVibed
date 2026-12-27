#!/usr/bin/env bash
# Offline x64 cross build for Linux hosts with rust-src, Clang and LLVM.
# For release CI prefer the Windows MSVC workflow and standard CRT startup.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
target=x86_64-pc-windows-msvc
export CARGO_TARGET_DIR="$root/target/portable"
src="$root/scripts/windows"
build="$CARGO_TARGET_DIR/cross"
remap="--remap-path-prefix=$HOME=/builder"
vendor="$(rustc --print sysroot)/lib/rustlib/src/rust/library/vendor"
lib="$build/sysroot/lib/rustlib/$target/lib"
dlltool=${DLLTOOL:-$(command -v llvm-dlltool || command -v llvm-dlltool-18)}
test -d "$vendor" || { echo 'Install the rust-src component for this toolchain.' >&2; exit 1; }
mkdir -p "$build/std/src" "$build/native" "$lib"
cat >"$build/std/Cargo.toml" <<'TOML'
[workspace]
[package]
name="luma-cross-std"
version="0.1.0"
edition="2024"
TOML
echo 'pub fn marker() {}' > "$build/std/src/lib.rs"
# Keep unstable build-std and the standard library vendor source private to
# this disposable dependency-free workspace. Do not patch rustup or Cargo.lock.
(
    cd "$build/std"
    CARGO_TARGET_DIR="$build/std/target" RUSTC_BOOTSTRAP=1 CARGO_PROFILE_RELEASE_PANIC=abort \
        CARGO_ENCODED_RUSTFLAGS="$remap" \
        cargo build -Zbuild-std=std,panic_abort --offline --release --target "$target" \
        --config 'source.crates-io.replace-with="bundled"' --config "source.bundled.directory=\"$vendor\"" \
        --message-format=json > "$build/std.jsonl"
)
python3 - "$lib" "$build/std.jsonl" <<'PY'
import json,sys,shutil
from pathlib import Path
dest=Path(sys.argv[1])
for old in dest.glob('*.rlib'):
    old.unlink()
for line in Path(sys.argv[2]).read_text().splitlines():
    packet=json.loads(line)
    if packet.get('reason')!='compiler-artifact':continue
    for path in map(Path,packet['filenames']):
        if path.suffix=='.rlib' and not path.name.startswith('libluma_'):
            shutil.copyfile(path,dest/path.name)
assert list(dest.glob('libstd-*.rlib')), "Missing std artifacts"
PY
for path in "$src"/*.def; do
    "$dlltool" -m i386:x86-64 -d "$path" -l "$build/native/$(basename "$path" .def).lib"
done
clang -target "$target" -ffreestanding -c "$src/start.c" -o "$build/native/start.obj"
clang -target "$target" -ffreestanding -DLUMA_DLL -c "$src/start.c" -o "$build/native/dll-start.obj"
clang -target "$target" -c "$src/stack.s" -o "$build/native/stack.obj"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
flags=("--sysroot=$build/sysroot" -Cpanic=abort "-Lnative=$build/native" -Clink-arg=/nodefaultlib
       "-Clink-arg=$build/native/stack.obj"
       -Clink-arg=kernel32.lib -Clink-arg=ucrtbase.lib -Clink-arg=ntdll.lib -Clink-arg=msvcrt.lib
       "$remap")
export CARGO_ENCODED_RUSTFLAGS
set_startup() {
    printf -v CARGO_ENCODED_RUSTFLAGS '%s\037' "${flags[@]:0:4}" \
        "-Clink-arg=/entry:$1" "-Clink-arg=$build/native/$2.obj" "${flags[@]:4}"
    CARGO_ENCODED_RUSTFLAGS=${CARGO_ENCODED_RUSTFLAGS%$'\037'}
}

set_startup DllMainCRTStartup dll-start
args=(--locked --offline --release --target "$target" -p luma-bridge --lib)
cargo clippy "${args[@]}" -- -D warnings
cargo build "${args[@]}"

set_startup mainCRTStartup start
args=(--locked --offline --release --target "$target" -p luma-portable -p luma-automation --bins)
cargo clippy "${args[@]}" -- -D warnings
cargo build "${args[@]}"

args=(--locked --offline --release --target "$target" -p luma-runtime --example player --example godot)
cargo clippy "${args[@]}" -- -D warnings
cargo build "${args[@]}"
