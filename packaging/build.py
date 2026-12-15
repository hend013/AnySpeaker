#!/usr/bin/env python3
"""Build AnySpeaker downloads in dist without installing or publishing them."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

from linux import formats, runtime

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
RUNTIME_HASHES = ROOT / "target/release/anyspeaker-runtime.sha256"
GTK = ROOT / "Cargo.toml"
PORTABLE = ROOT / "portable/Cargo.toml"
LINUX = "x86_64-unknown-linux-gnu"

DOWNLOADS = ("linux-x64.zip", "linux-x64.tar.gz", "linux-x64.flatpak", "linux-x64.AppImage")

# User-facing files keep the same relative links in every package.
HELP_FILES = ("LICENSE", "docs/GUIDE.md", "docs/FIREWALL.md", "docs/sync.html")
NOTICES = ("Third-party notices.txt", "opus-LICENSE.txt")
SHORTCUT_FILES = ("shortcuts.sh", "gnome/extension.js", "gnome/metadata.json")
PANEL_ICON = "assets/anyspeaker-panel.png"


def source_files():
    """The source ZIP can be rebuilt without a Git checkout or any local output."""
    files = {
        *HELP_FILES, "README.md", "docs/CONTRIBUTING.md", "docs/PACKAGING.md",
        "docs/PROTOCOL.md", "docs/RELEASE.md",
        "docs/screenshots/linux.png", "docs/screenshots/player.png",
        "docs/badges/ko-fi.png", "docs/badges/buy-me-a-coffee.png",
        "Cargo.toml", "Cargo.lock", "portable/Cargo.toml", "portable/Cargo.lock",
        "install.sh", "uninstall.sh",
        "assets/anyspeaker.png", "assets/anyspeaker.svg", "assets/anyspeaker-wordmark.svg",
        PANEL_ICON, "assets/anyspeaker-panel.svg", "assets/anyspeaker-panel-light.png",
        "assets/opus.wasm", "assets/opus-LICENSE.txt",
        "src/style.css", "src/maintenance.sh", "src/media/music.gst", "src/player/index.html", "src/player/style.css",
        "packaging/build.py", "packaging/verify.py", "packaging/release.py",
        "packaging/linux/runtime.py", "packaging/linux/launch.sh", "packaging/linux/fonts.conf",
        "packaging/linux/formats.py", f"packaging/linux/{formats.DESKTOP}", f"packaging/linux/{formats.METAINFO}",
        "packaging/linux/firewall-linux.sh", "packaging/linux/integrate.sh",
        *("packaging/linux/" + name for name in SHORTCUT_FILES),
        "tools/build-opus.sh", "tools/opus-decoder.c", "tools/icons.py", "tests/webaudio.html", "tests/browser-pair.html",
        ".gitignore", ".gitattributes", ".github/FUNDING.yml", ".github/pull_request_template.md",
    }
    for pattern in (
        "src/*.rs", "src/media/*.rs", "src/route/*.rs", "src/session/*.rs", "src/player/*.rs", "src/player/*.js",
        "portable/src/*.rs", "portable/src/server/*.rs",
        "tests/*.sh", "tests/*.cjs",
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


def compile_app(manifest):
    # Each crate has its own Cargo cache. Both executables are named anyspeaker.
    folder = manifest.parent / "target"
    run("cargo", "build", "--manifest-path", manifest, "--release", "--locked",
        "--target-dir", folder)
    binary = folder / "release/anyspeaker"
    if not binary.is_file():
        raise SystemExit(f"Cargo did not produce {binary}")
    return binary


def dependencies(manifest):
    data = metadata(manifest, "--filter-platform", LINUX)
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


def notices(dest, *manifests):
    packages = {}
    for manifest in manifests:
        packages.update(dependencies(manifest))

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


def copy_files(dest, files, base=ROOT):
    for name in files:
        source = base / name
        if source.is_symlink() or source.resolve() != source or not source.is_file():
            raise ValueError(f"Expected a regular project file: {name}")
        (dest / name).parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(source, dest / name)


def source_zip(folder):
    copy_files(folder, sorted(source_files()))
    # The recording is repository-only. Keep the offline instructions and screenshots.
    readme = folder / "README.md"
    before, demo, rest = readme.read_text(encoding="utf-8").partition("<!-- demo:start -->")
    if demo:
        _, after = rest.split("<!-- demo:end -->", 1)
        readme.write_text(before + after.lstrip("\n"), encoding="utf-8")
    return zip_folder(folder)


def zip_folder(folder):
    path = folder.parent / (folder.name + ".zip")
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


def linux_bundle(dest, payload):
    # Keep the tarball for existing installations that use it for updates.
    # Both archives contain exactly the same files, including the GTK runtime.
    support = dest / "support"
    shutil.copytree(payload / formats.DOCS, support)
    shutil.copytree(payload / formats.RUNTIME_DIR, dest / "runtime")
    shutil.copy2(payload / "bin/anyspeaker", dest / "anyspeaker")
    copy_files(dest, ("install.sh", "uninstall.sh"))
    copy_files(support, (*SHORTCUT_FILES, PANEL_ICON), payload / formats.SHORTCUTS)
    copy_files(support, ("firewall-linux.sh",), ROOT / "packaging/linux")
    shutil.copy2(RUNTIME_HASHES, support / "runtime.sha256")
    path = dest.parent / (dest.name + ".tar.gz")
    with tarfile.open(path, "w:gz", compresslevel=6) as out:
        out.add(dest, arcname=dest.name)
    save_download(path)
    save_download(zip_folder(dest))


FORMATS = {"flatpak": formats.flatpak, "appimage": formats.appimage}


def build(target):
    ver = version()
    if target != "source" and (sys.platform != "linux" or platform.machine() != "x86_64"):
        raise SystemExit("Use an x86-64 Linux host for the Linux packages.")
    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DIST) as temp:
        stage = Path(temp)
        name = f"AnySpeaker-{ver}-linux-x64"
        if target == "source":
            save_download(source_zip(stage / f"AnySpeaker-{ver}-source"))
            return

        # Build exactly once. No format or installer can choose another UI.
        payload = stage / "payload"
        formats.populate(payload, compile_app(GTK))
        copy_files(payload / formats.SHORTCUTS, (*SHORTCUT_FILES, "integrate.sh"), formats.HERE)
        copy_files(payload / formats.SHORTCUTS, (PANEL_ICON,))
        RUNTIME_HASHES.write_text(runtime.digest_list(payload / formats.RUNTIME_DIR), encoding="ascii")
        copy_files(payload / formats.DOCS, HELP_FILES)
        notices(payload / formats.DOCS, GTK)
        if target in ("linux", "all"):
            linux_bundle(stage / name, payload)
        for kind, package in FORMATS.items():
            if target in (kind, "all"):
                save_download(package(stage, payload, name))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["all", "linux", *FORMATS, "source"])
    build(parser.parse_args().target)
