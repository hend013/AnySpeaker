#!/usr/bin/env python3
"""Build AnySpeaker downloads in dist without installing or publishing them."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

from linux import formats
from macos.dmg import create_dmg

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
GTK = ROOT / "Cargo.toml"
PORTABLE = ROOT / "portable/Cargo.toml"
MAC_TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
MAC_MIN = "14.6"
GNU = "x86_64-pc-windows-gnu"
MSVC = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"

# User-facing files keep the same relative links on every platform.
HELP_FILES = ("LICENSE", "docs/GUIDE.md", "docs/FIREWALL.md", "docs/sync.html")
NOTICES = ("Third-party notices.txt", "opus-LICENSE.txt")
GNOME_FILES = ("gnome/extension.js", "gnome/metadata.json")


def source_files():
    """The source ZIP can be rebuilt without a Git checkout or any local output."""
    files = {
        *HELP_FILES, "README.md", "docs/CONTRIBUTING.md", "docs/PACKAGING.md",
        "docs/PROTOCOL.md", "docs/RELEASE.md",
        "docs/screenshots/linux.png", "docs/screenshots/player.png",
        "docs/badges/ko-fi.png", "docs/badges/buy-me-a-coffee.png",
        "Cargo.toml", "Cargo.lock", "portable/Cargo.toml", "portable/Cargo.lock",
        "portable/build.rs", "install.sh", "uninstall.sh",
        "assets/anyspeaker.png", "assets/anyspeaker.svg", "assets/anyspeaker-wordmark.svg",
        "assets/anyspeaker.icns", "assets/anyspeaker.ico", "assets/opus.wasm", "assets/opus-LICENSE.txt",
        "src/style.css", "src/maintenance.sh", "src/media/music.gst", "src/player/index.html", "src/player/style.css",
        "packaging/build.py", "packaging/verify.py", "packaging/release.py",
        "packaging/linux/formats.py", f"packaging/linux/{formats.DESKTOP}", f"packaging/linux/{formats.METAINFO}",
        "packaging/linux/firewall-linux.sh", *("packaging/linux/" + name for name in GNOME_FILES),
        "packaging/macos/build.command", "packaging/macos/dmg.py",
        "packaging/windows/Firewall.ps1", "packaging/windows/setup.iss",
        "tools/build-opus.sh", "tools/opus-decoder.c", "tools/icons.py", "tests/webaudio.html",
        ".gitignore", ".gitattributes", ".github/FUNDING.yml", ".github/pull_request_template.md",
    }
    for pattern in (
        "src/*.rs", "src/media/*.rs", "src/session/*.rs", "src/player/*.rs", "src/player/*.js",
        "portable/src/*.rs", "portable/src/server/*.rs",
        "tests/*.sh", "tests/*.ps1", "tests/*.cjs",
        ".github/ISSUE_TEMPLATE/*.md", ".github/workflows/*.yml",
    ):
        files.update(path.relative_to(ROOT).as_posix() for path in ROOT.glob(pattern))
    return files


def run(*cmd):
    subprocess.run([str(s) for s in cmd], cwd=ROOT, check=True)


def metadata(manifest, *extra):
    raw = subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1",
        "--manifest-path", str(manifest), *extra
    ], cwd=ROOT)
    return json.loads(raw)


def version():
    versions = {metadata(m, "--no-deps")["packages"][0]["version"] for m in (GTK, PORTABLE)}
    if len(versions) != 1:
        raise SystemExit("Keep Cargo.toml and portable/Cargo.toml at the same version.")
    return versions.pop()


def compile_app(manifest, triple):
    # Reuse each crate's normal Cargo cache. Both executables are named anyspeaker.
    folder = manifest.parent / "target"
    cmd = ["cargo", "build", "--manifest-path", manifest, "--release", "--locked",
           "--target-dir", folder]
    if triple != LINUX:
        cmd += ["--target", triple]
        folder /= triple
    if triple == GNU:
        # Use LLD for Windows import libraries, including winit's early imports.
        cmd[1] = "rustc"
        cmd += ["--", "-C", "link-arg=-fuse-ld=lld"]
    run(*cmd)
    name = "anyspeaker.exe" if "windows" in triple else "anyspeaker"
    binary = folder / "release" / name
    if not binary.is_file():
        raise SystemExit(f"Cargo did not produce {binary}")
    return binary


def dependencies(manifest, triple):
    data = metadata(manifest, "--filter-platform", triple)
    items = {p["id"]: p for p in data["packages"]}
    graph = {n["id"]: n["deps"] for n in data["resolve"]["nodes"]}
    todo = [data["resolve"]["root"]]
    seen = set()
    while todo:
        key = todo.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in graph[key]:
            if any(k["kind"] is None for k in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    return {key: items[key] for key in seen if items[key]["source"]}


def notices(dest, targets, *manifests):
    # A universal Mac app can have different dependencies in each slice.
    packages = {}
    for triple in targets:
        for manifest in manifests:
            packages.update(dependencies(manifest, triple))

    # A crate can have several notices. Share only byte-identical texts and
    # retain the filename and attribution for every crate and version.
    texts = {}
    with (dest / "Third-party notices.txt").open("wb") as out:
        out.write(b"Third-party notices\nNumbers in brackets refer to the full texts below.\n")
        for key in sorted(packages):
            pkg = packages[key]
            name, ver = pkg["name"], pkg["version"]
            out.write(f"\n{name} {ver}    {pkg['license'] or ''}\n".encode())
            out.write(f"https://crates.io/crates/{name}/{ver}\n".encode())
            base = Path(pkg["manifest_path"]).parent
            for path in sorted(base.iterdir()):
                if path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")) and path.is_file():
                    number = texts.setdefault(path.read_bytes(), len(texts) + 1)
                    out.write(f"  {path.name} [{number}]\n".encode())
        for text, number in texts.items():
            out.write(f"\n{'=' * 60}\n[{number}]\n\n".encode())
            out.write(text)
            out.write(b"\n")
    shutil.copy2(ROOT / "assets/opus-LICENSE.txt", dest)


def mac_info(ver):
    return {
        "CFBundleName": "AnySpeaker", "CFBundleDisplayName": "AnySpeaker",
        "CFBundleIdentifier": "app.anyspeaker.desktop", "CFBundlePackageType": "APPL",
        "CFBundleExecutable": "AnySpeaker", "CFBundleIconFile": "AnySpeaker.icns",
        "CFBundleVersion": ver, "CFBundleShortVersionString": ver,
        "CFBundleInfoDictionaryVersion": "6.0", "LSMinimumSystemVersion": MAC_MIN,
        "NSHighResolutionCapable": True,
        "NSAudioCaptureUsageDescription": "AnySpeaker sends your Mac’s audio to the device you pair.",
        "NSLocalNetworkUsageDescription": "AnySpeaker connects to your paired device on your local network.",
    }


def mac_app(dest, ver):
    if sys.platform != "darwin":
        raise SystemExit("Run the macOS build on a Mac with the Xcode command line tools.")
    os.environ["MACOSX_DEPLOYMENT_TARGET"] = MAC_MIN
    slices = [compile_app(PORTABLE, triple) for triple in MAC_TARGETS]
    app = dest / "AnySpeaker.app"
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    binary = contents / "MacOS/AnySpeaker"
    run("lipo", "-create", *slices, "-output", binary)
    run("lipo", binary, "-verify_arch", "arm64", "x86_64")
    binary.chmod(0o755)
    (contents / "Info.plist").write_bytes(plistlib.dumps(mac_info(ver)))
    run("plutil", "-lint", contents / "Info.plist")
    shutil.copy2(ROOT / "assets/anyspeaker.icns", contents / "Resources/AnySpeaker.icns")
    notices(dest, MAC_TARGETS, PORTABLE)
    identity = os.getenv("ANYSPEAKER_SIGN_IDENTITY") or "-"
    args = ["--options", "runtime", "--timestamp"] if identity != "-" else []
    run("codesign", "--force", "--sign", identity, *args, app)
    run("codesign", "--verify", "--strict", "--verbose=2", app)


def copy_files(dest, files, base=ROOT):
    for name in files:
        source = base / name
        if source.is_symlink() or source.resolve() != source or not source.is_file():
            raise ValueError(f"Expected a regular project file: {name}")
        (dest / name).parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(source, dest / name)


def archive(folder, linux):
    filename = folder.name + (".tar.gz" if linux else ".zip")
    path = folder.parent / filename
    if linux:
        with tarfile.open(path, "w:gz") as out:
            out.add(folder, arcname=folder.name)
    else:
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as out:
            for file in sorted(folder.rglob("*")):
                if file.is_file():
                    out.write(file, file.relative_to(folder.parent))
    return path


def save_download(path):
    filename = path.name
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    path.replace(DIST / filename)
    (DIST / (filename + ".sha256")).write_text(f"{digest}  {filename}\n", encoding="ascii")
    print(DIST / filename)


def linux_bundle(dest):
    shutil.copy2(compile_app(PORTABLE, LINUX), dest / "anyspeaker")
    copy_files(dest, ("install.sh", "uninstall.sh"))
    support = dest / "support"
    shutil.copy2(compile_app(GTK, LINUX), support / "anyspeaker-gtk")
    copy_files(support, ("assets/anyspeaker.png",))
    copy_files(support, (*GNOME_FILES, "firewall-linux.sh"), ROOT / "packaging/linux")
    notices(support, (LINUX,), PORTABLE, GTK)


def windows_setup(dest, ver):
    iscc = shutil.which("ISCC.exe")
    if not iscc:
        iscc = Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
        if not iscc.is_file():
            raise SystemExit("Install Inno Setup 6.3 or newer to build the Windows installer.")
    installer = dest.parent / (dest.name + "-setup.exe")
    run(iscc, "/Qp", f"/DAppVersion={ver}", f"/DPayload={dest}",
        f"/O{dest.parent}", f"/F{installer.stem}", ROOT / "packaging/windows/setup.iss")
    return installer


def build(target):
    ver = version()
    names = {"windows": "windows-x64", "windows-gnu": "windows-x64",
             "macos": "macos-universal", "linux": "linux-x64", "source": "source"}
    portable_formats = {"flatpak": formats.flatpak, "appimage": formats.appimage}
    if (target == "linux" or target in portable_formats) and (sys.platform != "linux" or platform.machine() != "x86_64"):
        raise SystemExit("Use an x86-64 Linux host for the Linux packages.")
    if target == "windows" and sys.platform != "win32":
        raise SystemExit("Build the installer on Windows. Use windows-gnu for a portable ZIP.")
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DIST) as temp:
        if target in portable_formats:
            stage = Path(temp)
            binary = compile_app(PORTABLE, LINUX)
            copy_files(stage / "docs", HELP_FILES)
            notices(stage / "docs", (LINUX,), PORTABLE)
            save_download(portable_formats[target](stage, binary, f"AnySpeaker-{ver}-linux-x64"))
            return
        dest = Path(temp) / f"AnySpeaker-{ver}-{names[target]}"
        dest.mkdir()
        if target == "source":
            copy_files(dest, sorted(source_files()))
            # The recording is repository-only. Keep the offline instructions and screenshots.
            readme = dest / "README.md"
            before, demo, rest = readme.read_text(encoding="utf-8").partition("<!-- demo:start -->")
            if demo:
                _, after = rest.split("<!-- demo:end -->", 1)
                readme.write_text(before + after.lstrip("\n"), encoding="utf-8")
        else:
            copy_files(dest / "support" if target == "linux" else dest, HELP_FILES)
            if target == "macos":
                mac_app(dest, ver)
                save_download(create_dmg(dest))
                return
            elif target == "linux":
                linux_bundle(dest)
            else:
                triple = {"windows": MSVC, "windows-gnu": GNU}[target]
                shutil.copy2(compile_app(PORTABLE, triple), dest / "AnySpeaker.exe")
                shutil.copy2(ROOT / "packaging/windows/Firewall.ps1", dest)
                notices(dest, (triple,), PORTABLE)
                if target == "windows":
                    save_download(windows_setup(dest, ver))
                    return
        save_download(archive(dest, target == "linux"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["macos", "windows", "windows-gnu", "linux", "appimage", "flatpak", "source"])
    build(parser.parse_args().target)
