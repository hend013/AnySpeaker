#!/usr/bin/env bash
# Use a disposable session bus so the test can never control the user's player.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
dbus-run-session -- env ANYSPEAKER_TEST_MPRIS=1 cargo test --locked --release -- \
    --ignored --exact remote::tests::media_buttons
