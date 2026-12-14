"""Verify download hashes, architecture, launch files and packaging boundaries."""
import hashlib
import plistlib
import struct
import sys
import tarfile
import zipfile
from pathlib import Path, PurePosixPath

DIST = Path(__file__).resolve().parents[1] / "dist"


def require(condition, error):
    if not condition:
        raise ValueError(error)


def verify(path):
    expected = Path(str(path) + ".sha256").read_text().split()
    require(expected == [hashlib.sha256(path.read_bytes()).hexdigest(), path.name], "Hash mismatch")
    zipped = path.suffix == ".zip"
    prefix = path.name.removesuffix(".zip").removesuffix(".tar.gz")
    with (zipfile.ZipFile(path) if zipped else tarfile.open(path)) as archive:
        files = {}
        if zipped:
            require(archive.testzip() is None, "Bad ZIP member")
        members = archive.infolist() if zipped else archive.getmembers()
        for item in members:
            if (item.is_dir() if zipped else item.isdir()):
                continue
            name = item.filename if zipped else item.name
            parts = PurePosixPath(name).parts
            if parts[0] == "__MACOSX" and prefix.endswith("-macos-universal"):
                continue
            require(parts[0] == prefix and ".." not in parts, f"Invalid path {name}")
            require(not {"generated_images", ".git", "cross-tools", "diagnostics.jsonl"}.intersection(parts),
                    f"Local files in download {name}")
            key = "/".join(parts[1:])
            require(key not in files, f"Duplicate path {key}")
            files[key] = item

        def read(key):
            return archive.read(files[key]) if zipped else archive.extractfile(files[key]).read()

        required = {"README.md", "GUIDE.md", "CONTRIBUTING.md", "FIREWALL.md", "PACKAGING.md", "LICENSE"}
        if prefix.endswith("-source"):
            required |= {"Cargo.lock", "portable/Cargo.lock", "src/main.rs", "portable/src/main.rs",
                         "Build for Mac.command", "assets/anyspeaker.icns", "assets/anyspeaker.ico",
                         ".github/workflows/packages.yml", ".github/workflows/checks.yml",
                         ".github/FUNDING.yml", "packaging/build.py", "packaging/verify.py",
                         "packaging/Firewall.ps1", "packaging/firewall-linux.sh", "tests/firewall.ps1",
                         "src/protocol.rs", "assets/opus.wasm"}
            require(all("target" not in PurePosixPath(s).parts for s in files), "Unexpected build cache")
        else:
            required |= {"Third-party notices.txt", "opus-LICENSE.txt"}
            if prefix.endswith("-windows-x64"):
                required |= {"Firewall.ps1"}
                binary = read("AnySpeaker.exe")
                pe = struct.unpack_from("<I", binary, 60)[0]
                require(binary[:2] == b"MZ" and binary[pe:pe+6] == b"PE\0\0\x64\x86", "Expected x64 PE")
                require(b".rsrc" in binary[pe:pe+4096], "Windows resources missing")
            elif prefix.endswith("-macos-universal"):
                base = "AnySpeaker.app/Contents/"
                required |= {base + "Resources/AnySpeaker.icns"}
                info = plistlib.loads(read(base + "Info.plist"))
                require(info.get("NSAudioCaptureUsageDescription") and info.get("NSLocalNetworkUsageDescription"),
                        "Missing privacy declarations")
                key = base + "MacOS/" + info["CFBundleExecutable"]
                binary = read(key)
                magic, count = struct.unpack_from(">II", binary)
                require(magic == 0xcafebabe and count == 2, "Expected a two-slice universal executable")
                arch = {struct.unpack_from(">I", binary, offset)[0] for offset in (8, 28)}
                require(arch == {0x01000007, 0x0100000c}, "Expected x86_64 and arm64")
                require(files[key].external_attr >> 16 & 0o111, "Mac executable bit missing")
            elif prefix.endswith("-linux-x64"):
                required |= {"README.md", "firewall-linux.sh", "install.sh", "gnome/extension.js",
                             "gnome/metadata.json", "assets/anyspeaker.png"}
                for key in ("anyspeaker", "target/release/anyspeaker"):
                    require(key in files, f"Missing Linux executable {key}")
                    binary = read(key)
                    require(binary[:5] == b"\x7fELF\x02" and binary[18:20] == b"\x3e\0",
                            f"Expected ELF x86-64 for {key}")
                    require(files[key].mode & 0o111, f"Missing executable bit on {key}")
            else:
                raise ValueError("Unknown platform")
        require(required <= files.keys(), f"Missing {required - files.keys()}")
    print("Verified", path.name)


if __name__ == "__main__":
    downloads = sorted(p for p in DIST.glob("AnySpeaker-*") if p.name.endswith((".tar.gz", ".zip")))
    if not downloads:
        sys.exit("No archives found")
    for download in downloads:
        verify(download)
