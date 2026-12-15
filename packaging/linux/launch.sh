#!/bin/bash
# One entry point for the extracted ZIP, installed archive, AppImage and Flatpak.
set -eu
launcher=$(/usr/bin/readlink -f -- "$0")
here=${launcher%/*}
if [[ $launcher -ef "$HOME/.local/bin/anyspeaker" ]]; then
    runtime="${XDG_DATA_HOME:-$HOME/.local/share}/anyspeaker/runtime"
elif [[ -d "$here/runtime" ]]; then
    runtime="$here/runtime"
else
    runtime="${here%/bin}/lib/anyspeaker"
fi
if [[ ! -x "$runtime/libexec/anyspeaker" || ! -x "$runtime/bin/pactl" ]]; then
    echo 'Incomplete AnySpeaker download. Extract the entire folder and run bash install.sh.' >&2
    exit 1
fi
# Colon and semicolon split loader search paths, even when shell-quoted.
if [[ $runtime == *[:\;]* ]]; then
    echo 'Move AnySpeaker to a folder without colons or semicolons.' >&2
    exit 1
fi

# Maintenance restores these before calling any host programs.
export ANYSPEAKER_RUNTIME="$runtime" ANYSPEAKER_HOST_PATH="$PATH"
for key in LD_LIBRARY_PATH XDG_DATA_DIRS FONTCONFIG_PATH GDK_PIXBUF_MODULE_FILE; do
    unset "ANYSPEAKER_HOST_$key"
    if [[ -v $key ]]; then export "ANYSPEAKER_HOST_$key=${!key}"; fi
done
export PATH="$runtime/bin:$PATH"
export LD_LIBRARY_PATH="$runtime/lib"
# Newer desktop font rules can be unreadable to an older Fontconfig.
# Use the desktop provider when available and test the bundled fallback.
if [[ ${1:-} == --check-runtime || ( ! -f /usr/lib/libfontconfig.so.1 &&
      ! -f /usr/lib64/libfontconfig.so.1 && ! -f /usr/lib/x86_64-linux-gnu/libfontconfig.so.1 ) ]]; then
    export LD_LIBRARY_PATH="$LD_LIBRARY_PATH:$runtime/lib/fonts"
    export FONTCONFIG_PATH="$runtime/share/fonts"
fi
if [[ -f "$runtime/lib/pixbuf-loaders.cache" ]]; then
    export GDK_PIXBUF_MODULE_FILE="$runtime/lib/pixbuf-loaders.cache"
fi
export XDG_DATA_DIRS="${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:$runtime/share"
export GSETTINGS_SCHEMA_DIR="$runtime/share/glib-2.0/schemas"
export GIO_MODULE_DIR="$runtime/lib/gio/modules"
unset GIO_EXTRA_MODULES
export PIPEWIRE_CONFIG_DIR="$runtime/share/pipewire" PIPEWIRE_MODULE_DIR="$runtime/lib/pipewire-0.3"
export SPA_PLUGIN_DIR="$runtime/lib/spa-0.2"
# Never scan the system's plugins or reuse its registry with our libgstreamer.
export GST_PLUGIN_SYSTEM_PATH_1_0="$runtime/lib/gstreamer-1.0" GST_PLUGIN_PATH_1_0=""
export GST_REGISTRY_1_0="${XDG_CACHE_HOME:-$HOME/.cache}/anyspeaker/gstreamer.bin" GST_REGISTRY_FORK=no
exec "$runtime/libexec/anyspeaker" "$@"
