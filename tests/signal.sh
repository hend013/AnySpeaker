#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
for size in 1024 512; do
frames=$((size-7))
gst-launch-1.0 -q interleave name=stereo ! audioconvert ! audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2 ! tee name=both \
  both. ! queue ! filesink location="$temp/raw" \
  both. ! queue ! adpcmenc blockalign="$size" ! filesink location="$temp/ima-$size" \
  audiotestsrc wave=sine freq=440 volume=0.50 num-buffers=480 samplesperbuffer="$frames" ! audio/x-raw,format=S16LE,rate=48000,channels=1 ! queue ! stereo.sink_0 \
  audiotestsrc wave=sine freq=997 volume=0.50 num-buffers=480 samplesperbuffer="$frames" ! audio/x-raw,format=S16LE,rate=48000,channels=1 ! queue ! stereo.sink_1
node tests/signal.cjs "$temp/raw" "$temp/ima-$size" "$size"
done
node tests/lossless.cjs "$temp"
node tests/music.cjs
if [[ ${1:-} == --bench ]]; then
    node tests/decoder-bench.cjs "$temp" "${2:-}"
fi
