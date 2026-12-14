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
from macos_dmg import create_dmg

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
GTK = ROOT / "Cargo.toml"
PORTABLE = ROOT / "portable/Cargo.toml"
MAC_TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
MAC_MIN = "14.6"
GNU = "x86_64-pc-windows-gnu"
MSVC = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"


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
    # The two crates share a name, so they need separate target directories.
    folder = ROOT / "target"
    cmd = ["cargo", "build", "--manifest-path", manifest, "--release", "--locked"]
    if manifest == PORTABLE:
        folder /= "portable"
        cmd += ["--target-dir", folder]
        if triple != LINUX:
            cmd += ["--target", triple]
            folder /= triple

        if triple == GNU:
            # Use LLD for Windows import libraries, including winit's early imports.
            cmd[1] = "rustc"
            cmd += ["--", "-C", "link-arg=-fuse-ld=lld"]
    else:
        cmd += ["--target-dir", folder]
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


def notices(dest, triple, *manifests):
    # Deduplicate crates shared by the portable player and the Linux installer.
    packages = {}
    for manifest in manifests:
        packages.update(dependencies(manifest, triple))
    with (dest / "Third-party notices.txt").open("w", encoding="utf-8") as out:
        for key in sorted(packages):
            pkg = packages[key]
            name, ver = pkg["name"], pkg["version"]
            print(f"\n{'=' * 60}\n{name} {ver}    {pkg['license'] or ''}", file=out)
            print(f"https://crates.io/crates/{name}/{ver}\n", file=out)
            base = Path(pkg["manifest_path"]).parent
            for path in sorted(base.iterdir()):
                if path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT")) and path.is_file():
                    print(path.read_text(encoding="utf-8", errors="replace"), file=out)
    shutil.copy2(ROOT / "assets/opus-LICENSE.txt", dest)


def mac_info(ver):
    return {
        "CFBundleName": "AnySpeaker", "CFBundleDisplayName": "AnySpeaker",
        "CFBundleIdentifier": "app.anyspeaker.desktop", "CFBundlePackageType": "APPL",
        "CFBundleExecutable": "AnySpeaker", "CFBundleIconFile": "AnySpeaker.icns",
        "CFBundleVersion": ver, "CFBundleShortVersionString": ver,
        "CFBundleInfoDictionaryVersion": "6.0", "LSMinimumSystemVersion": MAC_MIN,
        "NSHighResolutionCapable": True,
        "NSAudioCaptureUsageDescription": "AnySpeaker sends your Mac’s playback to the phone you pair.",
        "NSLocalNetworkUsageDescription": "AnySpeaker connects to your paired phone on your local network.",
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
    notices(dest, MAC_TARGETS[0], PORTABLE)
    identity = os.getenv("ANYSPEAKER_SIGN_IDENTITY") or "-"
    args = ["--options", "runtime", "--timestamp"] if identity != "-" else []
    run("codesign", "--force", "--sign", identity, *args, app)
    run("codesign", "--verify", "--strict", "--verbose=2", app)


DOCUMENTATION = ("README.md", "GUIDE.md", "CONTRIBUTING.md", "PACKAGING.md", "FIREWALL.md", "LICENSE")


def copy_files(dest, files):
    for name in files:
        (dest / name).parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(ROOT / name, dest / name)


def source_tree(dest):
    files = ["Cargo.toml", "Cargo.lock", "portable/Cargo.toml", "portable/Cargo.lock",
             "portable/build.rs", "install.sh", "uninstall.sh", "Build for Mac.command",
             *DOCUMENTATION, ".gitignore", ".gitattributes", ".github/FUNDING.yml",
             ".github/pull_request_template.md"]
    for glob in ["src/*.rs", "src/*.js", "src/*.html", "src/*.css", "portable/src/*.rs",
                 "tests/*.sh", "tests/*.ps1", "tests/*.html", "tests/*.cjs", "tools/*.sh", "tools/*.c", "packaging/*.sh", "packaging/*.ps1",
                 "assets/anyspeaker*.*", "assets/opus.wasm", "assets/opus-LICENSE.txt",
                 "gnome/extension.js", "gnome/metadata.json", "packaging/*.py", "packaging/*.iss",
                 "packaging/*.md",
                 ".github/ISSUE_TEMPLATE/*.md", ".github/workflows/*.yml"]:
        files.extend(p.relative_to(ROOT) for p in ROOT.glob(glob))
    copy_files(dest, files)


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
    copy_files(support, ("gnome/extension.js", "gnome/metadata.json"))
    shutil.copy2(ROOT / "packaging/firewall-linux.sh", support)
    notices(support, LINUX, PORTABLE, GTK)


def windows_setup(dest, ver):
    iscc = shutil.which("ISCC.exe")
    if not iscc:
        iscc = Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
        if not iscc.is_file():
            raise SystemExit("Install Inno Setup 6.3 or newer to build the Windows installer.")
    installer = dest.parent / (dest.name + "-setup.exe")
    run(iscc, "/Qp", f"/DAppVersion={ver}", f"/DPayload={dest}",
        f"/O{dest.parent}", f"/F{installer.stem}", ROOT / "packaging/windows.iss")
    return installer


def build(target):
    ver = version()
    names = {"windows": "windows-x64", "windows-gnu": "windows-x64",
             "macos": "macos-universal", "linux": "linux-x64", "source": "source"}
    if target == "linux" and (sys.platform != "linux" or platform.machine() != "x86_64"):
        raise SystemExit("Use an x86-64 Linux host for the Linux packages.")
    if target == "windows" and sys.platform != "win32":
        raise SystemExit("Build the installer on Windows. Use windows-gnu for a portable ZIP.")
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DIST) as temp:
        dest = Path(temp) / f"AnySpeaker-{ver}-{names[target]}"
        dest.mkdir()
        if target == "source":
            source_tree(dest)
        else:
            # Keep documentation and its linked offline checks usable after extraction.
            docs = dest / "support" if target == "linux" else dest
            copy_files(docs, (*DOCUMENTATION, "assets/anyspeaker.png", "assets/anyspeaker.svg",
                              "assets/anyspeaker-wordmark.svg", "assets/opus-LICENSE.txt",
                              "tests/sync.html", "tests/webaudio.html", "src/playout.js"))
            if target == "macos":
                mac_app(dest, ver)
                save_download(create_dmg(dest))
                return
            elif target == "linux":
                linux_bundle(dest)
            else:
                triple = {"windows": MSVC, "windows-gnu": GNU}[target]
                shutil.copy2(compile_app(PORTABLE, triple), dest / "AnySpeaker.exe")
                shutil.copy2(ROOT / "packaging/Firewall.ps1", dest)
                notices(dest, triple, PORTABLE)
                if target == "windows":
                    save_download(windows_setup(dest, ver))
                    return
        save_download(archive(dest, target == "linux"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["macos", "windows", "windows-gnu", "linux", "source"])
    build(parser.parse_args().target)
