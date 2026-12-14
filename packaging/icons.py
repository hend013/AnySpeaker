"""Regenerate all app icon exports from the shared vector artwork."""
from pathlib import Path
import struct
import subprocess

assets = Path(__file__).resolve().parents[1] / "assets"

def png(size):
    return subprocess.check_output(["rsvg-convert", "-w", str(size), str(assets / "anyspeaker.svg")])

def icons():
    (assets / "anyspeaker.png").write_bytes(png(1024))
    sizes = [16, 24, 32, 48, 64, 128, 256]
    directory = struct.pack("<HHH", 0, 1, len(sizes))
    data = b""
    for size in sizes:
        image = png(size)
        directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32,
                                 len(image), 6 + 16 * len(sizes) + len(data))
        data += image
    (assets / "anyspeaker.ico").write_bytes(directory + data)
    data = b""
    for tag, size in [(b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128),
                      (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024),
                      (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512)]:
        image = png(size)
        data += struct.pack(">4sI", tag, len(image) + 8) + image
    (assets / "anyspeaker.icns").write_bytes(struct.pack(">4sI", b"icns", len(data) + 8) + data)

if __name__ == "__main__":
    icons()
