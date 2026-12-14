#!/usr/bin/env bash
# Run the desktop session test against an isolated PipeWire server. The policy
# profile does not load hardware monitors. No changes to the user's audio graph.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ ${1:-} == --portable ]]; then
    export ANYSPEAKER_TEST_PORTABLE=1
    cargo test --manifest-path portable/Cargo.toml --locked --release --no-run
else
    cargo test --locked --release --no-run
fi
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
export ANYSPEAKER_TEST_RUNTIME="$temp"
node tests/player.cjs --fixture "$temp/phone.json"
export GIO_USE_VFS=local NO_AT_BRIDGE=1 GSETTINGS_BACKEND=memory G_DEBUG=fatal-criticals
if [[ -n ${WAYLAND_DISPLAY:-} && $WAYLAND_DISPLAY != /* ]]; then
    export WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
fi
export XDG_RUNTIME_DIR="$temp" PIPEWIRE_RUNTIME_DIR="$temp" PULSE_RUNTIME_PATH="$temp/pulse"
export PULSE_SERVER="unix:$temp/pulse/native" PIPEWIRE_REMOTE=pipewire-0
export XDG_STATE_HOME="$temp/state" XDG_CONFIG_HOME="$temp/config"
dbus-run-session -- bash -euo pipefail <<'SCRIPT'
pids=()
cleanup() {
    kill "${pids[@]}" 2>/dev/null || true
    wait || true
}
trap cleanup EXIT
pipewire >"$XDG_RUNTIME_DIR/core.log" 2>&1 &
pids+=("$!")
for i in {1..80}; do [[ -S "$XDG_RUNTIME_DIR/pipewire-0" ]] && break; sleep .05; done
[[ -S "$XDG_RUNTIME_DIR/pipewire-0" ]]
wireplumber --profile=policy >"$XDG_RUNTIME_DIR/policy.log" 2>&1 &
pids+=("$!")
pipewire-pulse >"$XDG_RUNTIME_DIR/pulse.log" 2>&1 &
pids+=("$!")
for i in {1..80}; do [[ -S "$XDG_RUNTIME_DIR/pulse/native" ]] && break; sleep .05; done
[[ -S "$XDG_RUNTIME_DIR/pulse/native" ]]
pactl load-module module-null-sink sink_name=isolated_test_output rate=48000 channels=2 >/dev/null
pactl set-default-sink isolated_test_output
if [[ ${ANYSPEAKER_TEST_PORTABLE:-} == 1 ]]; then
    timeout 15s cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact tray::tests::linux_activation --nocapture
    # Keep a separate playback client alive across pairing, Stop and disconnect.
    node -e '
        const data = Buffer.alloc(48000 * 2 * 60);
        for (let i = 0; i < data.length / 2; i++) {
            data.writeInt16LE(Math.round(512 * Math.sin(i * 2 * Math.PI * 440 / 48000)), 2 * i);
        }
        process.stdout.write(data);
    ' > "$XDG_RUNTIME_DIR/tone.pcm"
    pacat --playback --raw --rate=48000 --format=s16le --channels=1 < "$XDG_RUNTIME_DIR/tone.pcm" &
    pids+=("$!")
    for i in {1..80}; do [[ -n $(pactl list short sink-inputs) ]] && break; sleep .05; done
    timeout 30s cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact server::tests::portable_pipewire --nocapture
    FLATPAK_ID=io.github.hend013.AnySpeaker timeout 30s cargo test --manifest-path portable/Cargo.toml --locked --release -- --ignored --exact server::tests::portable_pipewire --nocapture
    exit
fi
# Exercise a timeout on the final restoration without delaying other commands.
export REAL_PACTL=$(command -v pactl)
cat >"$XDG_RUNTIME_DIR/pactl" <<'WRAPPER'
#!/usr/bin/env bash
if [[ -f "$XDG_RUNTIME_DIR/stall" && $1 == set-default-sink && $2 == isolated_test_output ]]; then
    exec sleep 10
fi
exec "$REAL_PACTL" "$@"
WRAPPER
chmod +x "$XDG_RUNTIME_DIR/pactl"
export PATH="$XDG_RUNTIME_DIR:$PATH"
# Use the test's Plasma watcher even on a GNOME development machine.
export XDG_CURRENT_DESKTOP=KDE
timeout 10s cargo test --locked --release -- --ignored --exact settings::cancel_update
timeout 30s cargo test --locked --release -- --ignored --exact session::tests::desktop_session --nocapture
SCRIPT
