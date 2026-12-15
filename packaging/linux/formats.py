"""Package the same GTK application without installing it on the build host."""
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile

from . import runtime

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
APP_ID = "io.github.hend013.AnySpeaker"
APPIMAGE_ID = f"{APP_ID}.AppImage"
SHORTCUTS = "share/anyspeaker"
DESKTOP = f"{APP_ID}.desktop"
METAINFO = f"{APP_ID}.metainfo.xml"
ICON = f"share/icons/hicolor/256x256/apps/{APP_ID}.png"
DOCS = f"share/doc/{APP_ID}"
RUNTIME_DIR = "lib/anyspeaker"
RUNTIME = "org.freedesktop.Platform"
BRANCH = "26.08"
TRAY = "org.kde.StatusNotifierWatcher"
MEDIA_PLAYERS = "org.mpris.MediaPlayer2.*"
WINDOW = "org.anyspeaker.Window"


def populate(prefix, binary):
    (prefix / "bin").mkdir(parents=True)
    shutil.copy2(runtime.LAUNCHER, prefix / "bin/anyspeaker")
    runtime.populate(prefix / RUNTIME_DIR, binary)
    for folder, name in (("applications", DESKTOP), ("metainfo", METAINFO)):
        dest = prefix / "share" / folder / name
        dest.parent.mkdir(parents=True)
        shutil.copy2(HERE / name, dest)
    icon = prefix / ICON
    icon.parent.mkdir(parents=True)
    subprocess.run(["rsvg-convert", "-w", "256", "-o", icon, ROOT / "assets/anyspeaker.svg"], check=True)


def flatpak(stage, payload, name):
    build = stage / "build"
    repo = stage / "repo"
    output = stage / (name + ".flatpak")
    subprocess.run(["flatpak", "build-init", build, APP_ID, "org.freedesktop.Sdk", RUNTIME, BRANCH], check=True)
    shutil.copytree(payload, build / "files", dirs_exist_ok=True)
    # Permit tray integration and MPRIS players without full session bus access.
    # No host filesystem or host commands.
    subprocess.run([
        "flatpak", "build-finish", "--command=anyspeaker", "--share=network", "--share=ipc",
        "--socket=wayland", "--socket=fallback-x11", "--socket=pulseaudio", "--device=dri",
        f"--talk-name={TRAY}", f"--talk-name={MEDIA_PLAYERS}", f"--own-name={WINDOW}", build,
    ], check=True)
    subprocess.run(["flatpak", "build-export", repo, build, "stable"], check=True)
    subprocess.run([
        "flatpak", "build-bundle", "--runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo",
        repo, output, APP_ID, "stable",
    ], check=True)
    return output


def tool(project, tag, filename, digest):
    """Keep pinned build tools out of the source ZIP. Verify cache hits too."""
    cache = ROOT / "target/appimage-tools"
    cache.mkdir(parents=True, exist_ok=True)
    path = cache / filename
    if not path.exists():
        url = f"https://github.com/AppImage/{project}/releases/download/{tag}/{filename}"
        with tempfile.TemporaryDirectory(dir=cache) as temp:
            part = Path(temp) / filename
            subprocess.run(["curl", "--proto", "=https", "-fsSL", "--retry", "3", "-o", part, url], check=True)
            if hashlib.sha256(part.read_bytes()).hexdigest() != digest:
                raise ValueError(f"Invalid checksum for {url}")
            part.replace(path)
    if path.is_symlink() or hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Invalid cached build tool: {path}")
    return path


def appimage(stage, payload, name):
    builder = tool("appimagetool", "1.9.1", "appimagetool-x86_64.AppImage",
                   "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0")
    runtime = tool("type2-runtime", "20251108", "runtime-x86_64",
                   "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d")
    builder.chmod(0o755)
    output = stage / (name + ".AppImage")
    appdir = stage / "AnySpeaker.AppDir"
    shutil.copytree(payload, appdir / "usr")
    # Keep a side-by-side Flatpak visible in the menu and associated with
    # its own windows, even after the AppImage is integrated.
    for file in (f"share/applications/{DESKTOP}", f"share/metainfo/{METAINFO}"):
        original = appdir / "usr" / file
        renamed = original.rename(original.with_name(original.name.replace(APP_ID, APPIMAGE_ID)))
        renamed.write_text(renamed.read_text().replace(APP_ID, APPIMAGE_ID))
    icon = ICON.replace(APP_ID, APPIMAGE_ID)
    (appdir / "usr" / ICON).rename(appdir / "usr" / icon)
    desktop = f"{APPIMAGE_ID}.desktop"
    (appdir / "AppRun").symlink_to("usr/bin/anyspeaker")
    (appdir / desktop).symlink_to(f"usr/share/applications/{desktop}")
    (appdir / f"{APPIMAGE_ID}.png").symlink_to(f"usr/{icon}")
    (appdir / ".DirIcon").symlink_to(f"{APPIMAGE_ID}.png")
    # Validate modern .metainfo.xml directly. This appimagetool release only
    # looks for the legacy .appdata.xml filename.
    meta = appdir / "usr/share/metainfo" / f"{APPIMAGE_ID}.metainfo.xml"
    subprocess.run(["appstreamcli", "validate", "--no-net", meta], check=True)
    subprocess.run([builder, "--appimage-extract-and-run", "--no-appstream", "--runtime-file", runtime, appdir, output],
                   cwd=stage, check=True)
    output.chmod(0o755)
    return output
