#!/bin/bash
# Run from Finder or Terminal on a Mac with the Xcode command line tools and Rust.
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Build the universal Mac app on a Mac."
    exit 1
fi
xcrun --sdk macosx --show-sdk-path >/dev/null
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 packaging/build.py macos
echo "Open the DMG in dist, drag AnySpeaker into Applications, then launch it from there."
