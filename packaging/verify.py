"""Verify the current version's packages on the host that built them."""
import configparser
import hashlib
import stat
from functools import cache
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

from build import DIST, DOWNLOADS, SHORTCUT_FILES, PANEL_ICON, HELP_FILES, NOTICES, ROOT, RUNTIME_HASHES, source_files, version
from linux import formats, runtime


def require(condition, error):
    if not condition:
        raise ValueError(error)


@cache
def expected_runtime():
    # This is the pristine staging inventory, kept outside the downloads.
    # Compare every format to it, even after the build environment is gone.
    expected = {}
    for line in RUNTIME_HASHES.read_text(encoding="ascii").splitlines():
        digest, name = line.split("  runtime/", 1)
        require(not name.startswith("/") and ".." not in PurePosixPath(name).parts, "Invalid runtime path")
        expected[name] = bytes.fromhex(digest)
    binary = (ROOT / "target/release/anyspeaker").read_bytes()
    require(binary[:5] == b"\x7fELF\x02" and binary[18:20] == b"\x3e\x00" and
            expected.get("libexec/anyspeaker") == hashlib.sha256(binary).digest(),
            "The staged runtime must contain the current x86-64 GTK build")
    return expected


def verify_runtime(launcher, folder):
    require(launcher.read_bytes() == runtime.LAUNCHER.read_bytes() and launcher.stat().st_mode & 0o111,
            "Wrong or non-executable AnySpeaker launcher")
    for name, digest in expected_runtime().items():
        file = folder / name
        require(hashlib.sha256(file.read_bytes()).digest() == digest, f"Different runtime file: {name}")
        if name.startswith(("bin/", "libexec/")):
            require(file.stat().st_mode & 0o111, f"Missing executable bit on {name}")
    runtime.verify_links(folder)


def smoke_test(launcher, temp):
    # No system commands on PATH, no inherited GTK, GIO or GStreamer paths.
    subprocess.run([launcher, "--check-runtime"], check=True, timeout=30, cwd=temp,
                   env={"HOME": str(temp), "PATH": "/nonexistent", "LANG": "C.UTF-8", "LD_BIND_NOW": "1"})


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
            regular = stat.S_ISREG(item.external_attr >> 16) if zipped else item.isfile()
            require(regular, f"Unexpected link or special file {name}")
            key = "/".join(parts[1:])
            require(key not in files, f"Duplicate path {key}")
            files[key] = item

        if prefix.endswith("-source"):
            required = source_files()
        elif prefix.endswith("-linux-x64"):
            support = (*HELP_FILES, *NOTICES, *SHORTCUT_FILES, PANEL_ICON,
                       "firewall-linux.sh", "runtime.sha256")
            required = {"support/" + name for name in support}
            required.update(("anyspeaker", "install.sh", "uninstall.sh"))
            required.update("runtime/" + name for name in expected_runtime())
        else:
            raise ValueError("Unknown platform")
        require(required <= files.keys(), f"Missing {required - files.keys()}")
        require(files.keys() <= required, f"Unexpected files {files.keys() - required}")

        if prefix.endswith("-source"):
            return
        with tempfile.TemporaryDirectory(prefix="AnySpeaker verify ") as temp:
            root = Path(temp)
            for key, item in files.items():
                dest = root / key
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(archive.read(item) if zipped else archive.extractfile(item).read())
                dest.chmod((item.external_attr >> 16 if zipped else item.mode) & 0o777)
            for script in ("install.sh", "uninstall.sh"):
                require((root / script).stat().st_mode & 0o111 and
                        (root / script).read_bytes() == (ROOT / script).read_bytes(), f"Invalid {script}")
            verify_runtime(root / "anyspeaker", root / "runtime")
            verify_shortcuts(root / "support", SHORTCUT_FILES)
            require((root / "support/runtime.sha256").read_text() == runtime.digest_list(root / "runtime"),
                    "Incorrect installer runtime manifest")
            smoke_test(root / "anyspeaker", root)


def verify_shortcuts(folder, files):
    for name in files:
        require((folder / name).read_bytes() == (formats.HERE / name).read_bytes(),
                f"Wrong desktop integration file: {name}")
    require((folder / PANEL_ICON).read_bytes() == (ROOT / PANEL_ICON).read_bytes(),
            "Wrong GNOME icon")


def verify_linux_app(prefix, app_id=formats.APP_ID):
    desktop = f"share/applications/{app_id}.desktop"
    metainfo = f"share/metainfo/{app_id}.metainfo.xml"
    icon = formats.ICON.replace(formats.APP_ID, app_id)
    expected = {"bin/anyspeaker", icon, desktop, metainfo}
    scripts = (*SHORTCUT_FILES, "integrate.sh")
    expected.update(f"{formats.SHORTCUTS}/{name}" for name in (*scripts, PANEL_ICON))
    expected.update(f"{formats.DOCS}/{name}" for name in (*HELP_FILES, *NOTICES))
    expected.update(f"{formats.RUNTIME_DIR}/{name}" for name in expected_runtime())
    actual = set()
    for p in prefix.rglob("*"):
        require(not p.is_symlink(), f"Unexpected link: {p}")
        if not p.is_dir():
            actual.add(p.relative_to(prefix).as_posix())
    require(actual == expected, f"Unexpected Linux payload: {actual ^ expected}")
    verify_shortcuts(prefix / formats.SHORTCUTS, scripts)
    verify_runtime(prefix / "bin/anyspeaker", prefix / formats.RUNTIME_DIR)
    for item, source in ((desktop, formats.DESKTOP), (metainfo, formats.METAINFO)):
        require((prefix / item).read_text() == (formats.HERE / source).read_text().replace(formats.APP_ID, app_id),
                f"Wrong Linux desktop metadata: {item}")
    require((prefix / icon).read_bytes().startswith(b"\x89PNG"), "Invalid icon")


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
            dict(metadata["Session Bus Policy"]) == {
                formats.TRAY: "talk", formats.MEDIA_PLAYERS: "talk", formats.WINDOW: "own"},
            "Unexpected Flatpak bus access")
    for item in (formats.ICON, f"share/applications/{formats.DESKTOP}"):
        require((tree / "export" / item).is_file(), f"Missing Flatpak export: {item}")
    verify_linux_app(tree / "files")
    # Test the actual launcher with only the declared Freedesktop platform.
    (tree / "var").mkdir()
    subprocess.run([
        "flatpak", "build", "--runtime", "--readonly", "--env=PATH=/nonexistent",
        "--env=XDG_CACHE_HOME=/tmp", tree, "/app/bin/anyspeaker", "--check-runtime",
    ], timeout=30, check=True)


def verify_appimage(path, temp):
    with path.open("rb") as stream:
        header = stream.read(20)
    require(header[8:11] == b"AI\x02" and header[18:20] == b"\x3e\x00" and path.stat().st_mode & 0o111,
            "Expected an executable x86-64 type 2 AppImage")
    subprocess.run([path, "--appimage-extract"], cwd=temp, stdout=subprocess.DEVNULL, check=True)
    root = temp / "squashfs-root"
    icon = formats.ICON.replace(formats.APP_ID, formats.APPIMAGE_ID)
    desktop = f"{formats.APPIMAGE_ID}.desktop"
    for entry, target in (("AppRun", "bin/anyspeaker"), (".DirIcon", icon),
                          (f"{formats.APPIMAGE_ID}.png", icon),
                          (desktop, f"share/applications/{desktop}")):
        require((root / entry).samefile(root / "usr" / target), f"Broken AppImage entry: {entry}")
    verify_linux_app(root / "usr", formats.APPIMAGE_ID)
    smoke_test(root / "AppRun", temp)


def verify(path):
    expected = Path(str(path) + ".sha256").read_text().split()
    require(expected == [hashlib.sha256(path.read_bytes()).hexdigest(), path.name], "Hash mismatch")
    if path.suffix in (".flatpak", ".AppImage"):
        with tempfile.TemporaryDirectory() as temp:
            check = verify_flatpak if path.suffix == ".flatpak" else verify_appimage
            check(path, Path(temp))
    else:
        verify_archive(path)
    print("Verified", path.name)


if __name__ == "__main__":
    ver = version()
    packages = (DIST / f"AnySpeaker-{ver}-{suffix}" for suffix in (*DOWNLOADS, "source.zip"))
    downloads = [path for path in packages if path.is_file()]
    if "--all" in sys.argv:
        missing = [name for name in DOWNLOADS if not (DIST / f"AnySpeaker-{ver}-{name}").is_file()]
        require(not missing, f"Missing Linux packages: {missing}")
    if not downloads:
        sys.exit("No downloads found for the current version")
    for download in downloads:
        verify(download)
