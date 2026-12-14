"""Regenerate the Linux launcher and browser icon from the vector artwork."""
from pathlib import Path
import subprocess

assets = Path(__file__).resolve().parents[1] / "assets"

if __name__ == "__main__":
    subprocess.run(["rsvg-convert", "-w", "1024", "-o", assets / "anyspeaker.png",
                    assets / "anyspeaker.svg"], check=True)
