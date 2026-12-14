"""Build and check the drag-to-Applications disk image using macOS tools."""
import os
from pathlib import Path
import plistlib
import subprocess
import tempfile


def create_dmg(dest: Path) -> Path:
    """Keep the signed app intact and group documentation beside it."""
    help_dir = dest / "Help"
    help_dir.mkdir()
    for item in list(dest.iterdir()):
        if item.name not in ("AnySpeaker.app", "Help"):
            item.rename(help_dir / item.name)
    (dest / "Applications").symlink_to("/Applications", target_is_directory=True)
    image = dest.parent / (dest.name + ".dmg")
    subprocess.run([
        "hdiutil", "create", "-volname", "AnySpeaker", "-srcfolder", dest,
        "-fs", "HFS+", "-format", "UDZO", image,
    ], check=True)
    return image


def _check_volume(volume: Path) -> None:
    link = volume / "Applications"
    if not link.is_symlink() or os.readlink(link) != "/Applications":
        raise ValueError("Missing Applications shortcut")
    for name in ("README.md", "GUIDE.md", "CONTRIBUTING.md", "FIREWALL.md",
                 "PACKAGING.md", "LICENSE", "Third-party notices.txt", "opus-LICENSE.txt"):
        if not (volume / "Help" / name).is_file():
            raise ValueError(f"Missing Help/{name}")
    app = volume / "AnySpeaker.app"
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if not (info.get("NSAudioCaptureUsageDescription") and info.get("NSLocalNetworkUsageDescription")):
        raise ValueError("Missing privacy declarations")
    if not (contents / "Resources/AnySpeaker.icns").is_file():
        raise ValueError("Missing Mac app icon")
    binary = contents / "MacOS/AnySpeaker"
    if info.get("CFBundleExecutable") != binary.name or not binary.stat().st_mode & 0o111:
        raise ValueError("Invalid Mac app executable")
    subprocess.run(["lipo", binary, "-verify_arch", "arm64", "x86_64"], check=True)
    subprocess.run(["codesign", "--verify", "--strict", "--verbose=2", app], check=True)


def verify_dmg(path: Path) -> None:
    """Inspect the mounted, read-only image instead of the staging directory."""
    subprocess.run(["hdiutil", "verify", path], check=True)
    with tempfile.TemporaryDirectory() as temp:
        volume = Path(temp) / "AnySpeaker"
        volume.mkdir()
        subprocess.run([
            "hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen",
            "-mountpoint", volume, path,
        ], check=True)
        try:
            _check_volume(volume)
        finally:
            subprocess.run(["hdiutil", "detach", volume], check=True)
