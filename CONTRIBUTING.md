# Contributing to AnySpeaker

For a bug report, include the computer OS, phone model, browser, playback mode and steps that reproduce the problem. Describe whether the phone can open the page and whether desktop audio returns after Stop. If reporting stutter, a few timing readings from the phone are usually enough. Remove pairing links, QR codes, identifying details and private addresses before posting.

## Project layout

- `portable/` builds the desktop app for Windows, macOS and Linux.
- The root Rust crate builds the optional Linux GTK desktop integration.
- `src/player.html`, the player scripts, `src/protocol.rs`, `src/flow.rs` and `src/report.rs` are shared by both builds.
- `packaging/` builds and verifies downloads. Keep the two Cargo versions in sync.

## Local checks

Install stable Rust with Clippy and rustfmt, plus Node.js 22 or newer. From the repository root, run

```sh
cargo fmt --manifest-path portable/Cargo.toml --check
cargo clippy --manifest-path portable/Cargo.toml --locked --release --all-targets -- -D warnings
cargo test --manifest-path portable/Cargo.toml --locked --release
node tests/player.cjs
node tests/playout.cjs
```

For Linux desktop changes, run the [GTK and signal checks](GUIDE.md#build-and-tests). The [packaging guide](PACKAGING.md#checks-before-distribution) explains how to run the isolated audio tests and browser playback test.

## Pull requests

Describe the change and the platforms you tested. Distinguish a compile check from playback on a real device. Changes to the player or audio route should cover Stop, reconnect, a second listener and the original desktop output after disconnect. Keep pairing on the private LAN and firewall changes opt-in.
