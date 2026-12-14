#!/usr/bin/env bash
# Optional rebuild of the embedded phone decoder. Requires clang, wasm-ld
# and WASI headers. No libc or host calls are linked into the final module.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
version=1.6.1
archive="opus-$version.tar.gz"
mkdir -p target/opus
cd target/opus
if [[ ! -f "$archive" ]]; then
    curl --fail --location --retry 2 "https://downloads.xiph.org/releases/opus/$archive" -o "$archive.tmp"
    mv "$archive.tmp" "$archive"
fi
echo "6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1  $archive" | sha256sum -c -
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$archive" -C "$work"
cd "$work/opus-$version"
# Only the generic, fixed-point sources. wasm-ld removes unreachable code.
mapfile -t sources < <(awk '/^(CELT_SOURCES|SILK_SOURCES|SILK_SOURCES_FIXED) =/{take=1;next}
    /^$/{take=0} take && $1 ~ /\.c$/ {print $1}' celt_sources.mk silk_sources.mk)
clang --target=wasm32-wasip1 --sysroot="${WASI_SYSROOT:-/usr/share/wasi-sysroot}" \
    -std=c11 -O3 -flto -mbulk-memory -nostdlib -fno-strict-aliasing \
    -DOPUS_BUILD -DFIXED_POINT -DDISABLE_FLOAT_API -DVAR_ARRAYS -DHAVE_LRINT -DHAVE_LRINTF \
    -Iinclude -Icelt -Isilk -Isilk/fixed -I. \
    "$root/tools/opus-decoder.c" src/opus.c src/opus_decoder.c src/extensions.c "${sources[@]}" \
    -Wl,--no-entry,--strip-all,--export=reset,--export=decode,--export=input,--export=output \
    -Wl,--stack-first,-z,stack-size=131072,--initial-memory=262144,--max-memory=262144 \
    -o decoder.wasm
install -m644 decoder.wasm "$root/assets/opus.wasm"
cp COPYING "$root/assets/opus-LICENSE.txt"
