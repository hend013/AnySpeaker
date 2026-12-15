#!/usr/bin/env bash
# Run the desktop session test against an isolated PipeWire server. The policy
# profile does not load hardware monitors. No changes to the user's audio graph.
set -euo pipefail
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
export XDG_CACHE_HOME="$temp/cache"
# Build once outside the timed cases. All cases must exercise the same
# binary even if another Cargo command runs while this suite is active.
if [[ ${1:-} != --portable ]]; then
    harness=$(cargo test --locked --release --no-run --bin anyspeaker --message-format=json-render-diagnostics |
        python3 -c 'import json, sys
exe, = [m["executable"] for m in map(json.loads, sys.stdin) if m.get("executable") and m["profile"]["test"]]
print(exe)')
    export ANYSPEAKER_TEST_HARNESS="$temp/tests"
    install -m755 "$harness" "$ANYSPEAKER_TEST_HARNESS"
fi
if [[ ${1:-} == --portable ]]; then
    export ANYSPEAKER_TEST_PORTABLE=1
    cargo test --manifest-path portable/Cargo.toml --locked --release --no-run
elif [[ ${1:-} == --bundle ]]; then
    # Build the ZIP first with python3 packaging/build.py linux. Test a private
    # copy with the real launcher, swapping only the app for its test harness.
    version=$(cd packaging && python3 -c 'import build; print(build.version())')
    name="AnySpeaker-$version-linux-x64"
    (cd dist && sha256sum --check "$name.zip.sha256")
    unzip -q "dist/$name.zip" -d "$temp"
    mv "$temp/$name" "$temp/bundle"
    "$temp/bundle/anyspeaker" --check-runtime
    install -m755 "$ANYSPEAKER_TEST_HARNESS" "$temp/bundle/runtime/libexec/anyspeaker"
fi
export ANYSPEAKER_TEST_RUNTIME="$temp"
if [[ ${1:-} == --bench ]]; then
    export ANYSPEAKER_BENCH_SECONDS="${ANYSPEAKER_BENCH_SECONDS:-5}"
    if ! [[ $ANYSPEAKER_BENCH_SECONDS =~ ^[1-9][0-9]{0,4}$ ]]; then
        echo 'Set ANYSPEAKER_BENCH_SECONDS to 1–99999 seconds per stage.' >&2
        exit 1
    fi
else
    node tests/player.cjs --fixture "$temp/phone.json"
fi
export GIO_USE_VFS=local NO_AT_BRIDGE=1 GSETTINGS_BACKEND=memory G_DEBUG=fatal-criticals
if [[ -n ${WAYLAND_DISPLAY:-} && $WAYLAND_DISPLAY != /* ]]; then
    export WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
fi
export XDG_RUNTIME_DIR="$temp" PIPEWIRE_RUNTIME_DIR="$temp" PULSE_RUNTIME_PATH="$temp/pulse"
export PULSE_SERVER="unix:$temp/pulse/native" PIPEWIRE_REMOTE=pipewire-0
export XDG_STATE_HOME="$temp/state" XDG_CONFIG_HOME="$temp/config"
dbus-run-session -- bash -euo pipefail -s -- "${1:-}" <<'SCRIPT'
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
if [[ $1 == --bench ]]; then
    # Keep a real stereo signal on the private graph for the whole run.
    gst-launch-1.0 -q audiotestsrc is-live=true volume=0.2 samplesperbuffer=480 \
        ! audio/x-raw,rate=48000,channels=2 ! pulsesink &
    pids+=("$!")
    for i in {1..80}; do [[ -n $(pactl list short sink-inputs) ]] && break; sleep .05; done
    [[ -n $(pactl list short sink-inputs) ]]
    timeout "$((4 * ANYSPEAKER_BENCH_SECONDS + 60))s" "$ANYSPEAKER_TEST_HARNESS" \
        --ignored --exact session::bench::streaming --nocapture
    exit
fi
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
if [[ -d "$XDG_RUNTIME_DIR/bundle" ]]; then
    runner=("$XDG_RUNTIME_DIR/bundle/anyspeaker")
    # The launcher prepends its own bin directory. Wrap pactl there so even
    # the timeout case runs through the packaged tools and libraries.
    wrapper="$XDG_RUNTIME_DIR/bundle/runtime/bin/pactl"
    export REAL_PACTL="$wrapper.real"
    mv "$wrapper" "$REAL_PACTL"
else
    runner=("$ANYSPEAKER_TEST_HARNESS")
    wrapper="$XDG_RUNTIME_DIR/pactl"
    export REAL_PACTL=$(command -v pactl)
    export PATH="$XDG_RUNTIME_DIR:$PATH"
fi
cat >"$wrapper" <<'WRAPPER'
#!/usr/bin/env bash
# Simulate a lost event subscription once. The volume worker must reconnect.
if [[ $1 == subscribe && ! -e "$XDG_RUNTIME_DIR/subscribed" ]]; then
    touch "$XDG_RUNTIME_DIR/subscribed"
    exit 1
fi
if [[ -f "$XDG_RUNTIME_DIR/stall" && $1 == set-default-sink && $2 == isolated_test_output ]]; then
    exec sleep 10
fi
exec "$REAL_PACTL" "$@"
WRAPPER
chmod +x "$wrapper"
# Use the test's Plasma watcher even on a GNOME development machine.
export XDG_CURRENT_DESKTOP=KDE
dbus-run-session -- timeout 12s "${runner[@]}" --ignored --exact theme::tests::desktop_colours
timeout 10s "${runner[@]}" --ignored --exact settings::cancel_update
timeout 10s "${runner[@]}" --ignored --exact settings::shortcut_dialog
timeout 10s "${runner[@]}" --ignored --exact settings::capture_settings
timeout 20s "${runner[@]}" --ignored --exact route::tests::application_stream --nocapture
if [[ -n ${ANYSPEAKER_CHROME:-} ]]; then
    timeout 35s "${runner[@]}" --ignored --exact session::browser::simultaneous_webrtc --nocapture
fi
timeout 40s "${runner[@]}" --ignored --exact session::tests::desktop_session --nocapture
SCRIPT
