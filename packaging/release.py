"""Publish the three verified Linux packages and their checksums."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

from build import DIST, DOWNLOADS, ROOT, version


def prepare(downloads, out, ver):
    # Stable filenames keep README download links valid across releases.
    checksums = []
    assets = []
    for suffix in DOWNLOADS:
        source = downloads / f"AnySpeaker-{ver}-{suffix}"
        data = source.read_bytes()
        actual = hashlib.sha256(data).hexdigest()
        expected = Path(str(source) + ".sha256").read_text().split()
        if not data or expected != [actual, source.name]:
            raise ValueError(f"Invalid checksum for {source.name}")
        asset = out / f"AnySpeaker-{suffix}"
        asset.write_bytes(data)
        assets.append(asset)
        checksums.append(f"{actual}  {asset.name}\n")
    manifest = out / "SHA256SUMS.txt"
    manifest.write_text("".join(checksums), encoding="ascii")
    return [*assets, manifest]


if __name__ == "__main__":
    ver = version()
    with tempfile.TemporaryDirectory() as tmp:
        files = prepare(DIST, Path(tmp), ver)
        subprocess.run([
            "gh", "release", "create", f"v{ver}", "--repo", os.environ["GITHUB_REPOSITORY"],
            "--target", os.environ["GITHUB_SHA"], "--title", f"AnySpeaker {ver}",
            "--notes-file", ROOT / "docs/RELEASE.md", *files,
        ], check=True)
