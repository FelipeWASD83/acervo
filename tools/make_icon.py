"""Renders icon/icon.svg into icon/icon.ico (16 to 256 px) and icon/icon.png, through Microsoft Edge without a window.

Usage (project folder): python tools/make_icon.py
Needs Pillow (pip install pillow) and Microsoft Edge (present on every Windows 10/11).
"""
import io
import os
import struct
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SVG = ROOT / "icon" / "icon.svg"
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
EDGES = [
    Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "Microsoft/Edge/Application/msedge.exe",
    Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "Microsoft/Edge/Application/msedge.exe",
]


def render(svg: Path, out: Path, size: int) -> None:
    edge = next((e for e in EDGES if e.exists()), None)
    if edge is None:
        raise SystemExit("Microsoft Edge not found")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        page = Path(tmp) / "p.html"
        page.write_text(
            "<!doctype html><meta charset='utf-8'><style>html,body{margin:0;background:transparent;overflow:hidden}"
            "svg{display:block;width:256px;height:256px}</style>" + svg.read_text(encoding="utf-8"),
            encoding="utf-8",
        )
        subprocess.run(
            [str(edge), "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run",
             f"--user-data-dir={Path(tmp) / 'profile'}", "--default-background-color=00000000",
             f"--force-device-scale-factor={size / 256}", "--window-size=256,256", f"--screenshot={out}", page.as_uri()],
            capture_output=True, timeout=60,
        )
        # Edge hands the screenshot to a child process that may finish after the main one returns
        for _ in range(100):
            if out.exists() and out.stat().st_size > 0:
                break
            time.sleep(0.1)
    if not out.exists():
        raise SystemExit("Edge did not render the icon")


def main():
    with tempfile.TemporaryDirectory() as tmp:
        big = Path(tmp) / "icon.png"
        render(SVG, big, 1024)
        master = Image.open(big).convert("RGBA").resize((1024, 1024), Image.LANCZOS)
    master.resize((256, 256), Image.LANCZOS).save(ROOT / "icon" / "icon.png")
    blobs = []
    for s in SIZES:
        im = master.resize((s, s), Image.LANCZOS)
        if s <= 48:
            im = im.filter(ImageFilter.UnsharpMask(radius=0.6, percent=60, threshold=1))
        buf = io.BytesIO()
        im.save(buf, "PNG", optimize=True)
        blobs.append((s, buf.getvalue()))
    header = struct.pack("<HHH", 0, 1, len(blobs))
    offset = 6 + 16 * len(blobs)
    entries = data = b""
    for s, b in blobs:
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(b), offset)
        data += b
        offset += len(b)
    (ROOT / "icon" / "icon.ico").write_bytes(header + entries + data)
    print("icon.ico", SIZES)


if __name__ == "__main__":
    main()
