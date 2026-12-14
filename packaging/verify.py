"""Verify the current version's packages on the host that built them."""
import hashlib
import struct
import sys
import tarfile
import zipfile
from pathlib import Path, PurePosixPath

from build import DIST, GNOME_FILES, HELP_FILES, NOTICES, source_files, version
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


def verify(path):
    expected = Path(str(path) + ".sha256").read_text().split()
    require(expected == [hashlib.sha256(path.read_bytes()).hexdigest(), path.name], "Hash mismatch")
    if path.name.endswith("-macos-universal.dmg"):
        verify_dmg(path, (*HELP_FILES, *NOTICES))
    elif path.name.endswith("-windows-x64-setup.exe"):
        verify_windows(path.read_bytes(), installer=True)
    else:
        verify_archive(path)
    print("Verified", path.name)


if __name__ == "__main__":
    downloads = sorted(p for p in DIST.glob(f"AnySpeaker-{version()}-*")
                       if p.name.endswith((".tar.gz", ".zip", ".exe", ".dmg")))
    if not downloads:
        sys.exit("No downloads found for the current version")
    for download in downloads:
        verify(download)
