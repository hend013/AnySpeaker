"""Regenerate the launcher icon and transparent header and GNOME icons."""
from pathlib import Path
import subprocess

assets = Path(__file__).resolve().parents[1] / "assets"

if __name__ == "__main__":
    for name, width in (("anyspeaker", 1024), ("anyspeaker-panel", 80)):
        subprocess.run(["rsvg-convert", "-w", str(width), "-o", assets / f"{name}.png",
                        assets / f"{name}.svg"], check=True)

    # The device outline follows the wordmark. Keep the waveform orange.
    panel = (assets / "anyspeaker-panel.svg").read_text()
    light = panel.replace("#f4eee2", "#252422").replace("#f58243", "#c05c22")
    subprocess.run(["rsvg-convert", "-w", "80", "-o", assets / "anyspeaker-panel-light.png"],
                   input=light.encode(), check=True)
