"""Verify the current version's packages on the host that built them."""
import configparser
import hashlib
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

from build import DIST, GNOME_FILES, HELP_FILES, NOTICES, source_files, version
from linux import formats
from macos.dmg import verify_dmg


def require(condition, error):
    if not condition:
        raise ValueError(error)


def verify_windows(binary, installer=False):
    pe = struct.unpack_from("<I", binary, 60)[0]
    require(binary[:2] == b"MZ" and binary[pe:pe+4] == b"PE\0\0", "Invalid Windows executable")
    # Inno's bootstrapper can be 32-bit. tests/windows-install.ps1 checks
    # the installed payload on the Windows runner before it can be released.
    if not installer:
        require(binary[pe+4:pe+6] == b"\x64\x86", "Expected x64 PE")
    require(b".rsrc" in binary[pe:pe+4096], "Windows resources missing")


def verify_archive(path):
    zipped = path.suffix == ".zip"
    prefix = path.name.removesuffix(".zip").removesuffix(".tar.gz")
    with (zipfile.ZipFile(path) if zipped else tarfile.open(path)) as archive:
        files = {}
        if zipped:
            require(archive.testzip() is None, "Bad ZIP member")
        members = archive.infolist() if zipped else archive.getmembers()
        for item in members:
            name = item.filename if zipped else item.name
            parts = PurePosixPath(name).parts
            require(parts and parts[0] == prefix and ".." not in parts, f"Invalid path {name}")
            require(not {".archive", "generated_images", ".git", "cross-tools", "diagnostics.jsonl", "target",
                         "__pycache__", ".env"}.intersection(parts), f"Local files in download {name}")
            if item.is_dir() if zipped else item.isdir():
                continue
            require(zipped or item.isfile(), f"Unexpected link or special file {name}")
            key = "/".join(parts[1:])
            require(key not in files, f"Duplicate path {key}")
            files[key] = item

        def read(key):
            require(key in files, f"Missing {key}")
            return archive.read(files[key]) if zipped else archive.extractfile(files[key]).read()

        if prefix.endswith("-source"):
            required = source_files()
        elif prefix.endswith("-windows-x64"):
            required = {*HELP_FILES, *NOTICES, "Firewall.ps1", "AnySpeaker.exe"}
            verify_windows(read("AnySpeaker.exe"))
        elif prefix.endswith("-linux-x64"):
            support = (*HELP_FILES, *NOTICES, *GNOME_FILES, "assets/anyspeaker.png",
                       "firewall-linux.sh", "anyspeaker-gtk")
            required = {"support/" + name for name in support}
            required.update(("anyspeaker", "install.sh", "uninstall.sh"))
            for key in ("anyspeaker", "support/anyspeaker-gtk", "install.sh", "uninstall.sh"):
                require(key in files, f"Missing Linux executable {key}")
                require(files[key].mode & 0o111, f"Missing executable bit on {key}")
                if not key.endswith(".sh"):
                    binary = read(key)
                    require(binary[:5] == b"\x7fELF\x02" and binary[18:20] == b"\x3e\0",
                            f"Expected ELF x86-64 for {key}")
        else:
            raise ValueError("Unknown platform")
        require(required <= files.keys(), f"Missing {required - files.keys()}")
        require(files.keys() <= required, f"Unexpected files {files.keys() - required}")


def verify_linux_app(prefix):
    desktop = f"share/applications/{formats.DESKTOP}"
    metainfo = f"share/metainfo/{formats.METAINFO}"
    expected = {"bin/anyspeaker", formats.ICON, desktop, metainfo}
    expected.update(f"{formats.DOCS}/{name}" for name in (*HELP_FILES, *NOTICES))
    actual = {p.relative_to(prefix).as_posix() for p in prefix.rglob("*") if not p.is_dir()}
    require(actual == expected, f"Unexpected Linux payload: {actual ^ expected}")
    binary = prefix / "bin/anyspeaker"
    with binary.open("rb") as stream:
        header = stream.read(20)
    require(header[:5] == b"\x7fELF\x02" and header[18:20] == b"\x3e\x00" and binary.stat().st_mode & 0o111,
            "Expected executable x86-64 AnySpeaker")
    for item in (desktop, metainfo):
        require((prefix / item).read_bytes() == (formats.HERE / Path(item).name).read_bytes(),
                f"Wrong Linux desktop metadata: {item}")
    require((prefix / formats.ICON).read_bytes().startswith(b"\x89PNG"), "Invalid icon")


def verify_flatpak_context(values):
    context = {key: set(value.rstrip(";").split(";")) for key, value in values.items()}
    # Flatpak 1.14 on Ubuntu 24.04 writes both flags for --socket=fallback-x11.
    # The fallback flag takes precedence. Never accept x11 by itself.
    if "fallback-x11" in context.get("sockets", set()):
        context["sockets"].discard("x11")
    require(context == {"shared": {"ipc", "network"}, "devices": {"dri"},
                        "sockets": {"fallback-x11", "wayland", "pulseaudio"}},
            f"Unexpected Flatpak permissions: {dict(values)}")


def verify_flatpak(path, temp):
    repo, tree = temp / "repo", temp / "tree"
    ref = f"app/{formats.APP_ID}/x86_64/stable"
    subprocess.run(["ostree", f"--repo={repo}", "init", "--mode=archive-z2"], check=True)
    subprocess.run(["flatpak", "build-import-bundle", repo, path], check=True)
    subprocess.run(["ostree", f"--repo={repo}", "checkout", "--user-mode", ref, tree], check=True)
    metadata = configparser.ConfigParser()
    metadata.optionxform = str
    metadata.read(tree / "metadata")
    app = metadata["Application"]
    require(app["name"] == formats.APP_ID and app["command"] == "anyspeaker" and
            app["runtime"] == f"{formats.RUNTIME}/x86_64/{formats.BRANCH}", "Wrong Flatpak runtime or entry point")
    verify_flatpak_context(metadata["Context"])
    require(set(metadata.sections()) == {"Application", "Context", "Session Bus Policy"} and
            dict(metadata["Session Bus Policy"]) == {formats.TRAY: "talk", formats.WINDOW: "own"},
            "Unexpected Flatpak bus access")
    for item in (formats.ICON, f"share/applications/{formats.DESKTOP}"):
        require((tree / "export" / item).is_file(), f"Missing Flatpak export: {item}")
    verify_linux_app(tree / "files")
    # The executable is compiled on the build host. Check its dynamic links
    # against the actual Flatpak runtime before including it in a release.
    (tree / "var").mkdir()
    subprocess.run([
        "flatpak", "build", "--runtime", "--readonly", tree, "sh", "-ec",
        "command -v pactl && command -v parec && command -v timeout && "
        "/lib64/ld-linux-x86-64.so.2 --list /app/bin/anyspeaker",
    ], stdout=subprocess.DEVNULL, check=True)


def verify_appimage(path, temp):
    with path.open("rb") as stream:
        header = stream.read(20)
    require(header[8:11] == b"AI\x02" and header[18:20] == b"\x3e\x00" and path.stat().st_mode & 0o111,
            "Expected an executable x86-64 type 2 AppImage")
    subprocess.run([path, "--appimage-extract"], cwd=temp, stdout=subprocess.DEVNULL, check=True)
    root = temp / "squashfs-root"
    for entry, target in (("AppRun", "bin/anyspeaker"), (".DirIcon", formats.ICON),
                          (f"{formats.APP_ID}.png", formats.ICON),
                          (formats.DESKTOP, f"share/applications/{formats.DESKTOP}")):
        require((root / entry).samefile(root / "usr" / target), f"Broken AppImage entry: {entry}")
    verify_linux_app(root / "usr")


def verify(path):
    expected = Path(str(path) + ".sha256").read_text().split()
    require(expected == [hashlib.sha256(path.read_bytes()).hexdigest(), path.name], "Hash mismatch")
    if path.suffix in (".flatpak", ".AppImage"):
        with tempfile.TemporaryDirectory() as temp:
            check = verify_flatpak if path.suffix == ".flatpak" else verify_appimage
            check(path, Path(temp))
    elif path.name.endswith("-macos-universal.dmg"):
        verify_dmg(path, (*HELP_FILES, *NOTICES))
    elif path.name.endswith("-windows-x64-setup.exe"):
        verify_windows(path.read_bytes(), installer=True)
    else:
        verify_archive(path)
    print("Verified", path.name)


if __name__ == "__main__":
    downloads = sorted(p for p in DIST.glob(f"AnySpeaker-{version()}-*")
                       if p.name.endswith((".tar.gz", ".zip", ".exe", ".dmg", ".AppImage", ".flatpak")))
    if not downloads:
        sys.exit("No downloads found for the current version")
    for download in downloads:
        verify(download)
