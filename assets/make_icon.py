# /// script
# dependencies = ["resvg-py"]
# ///
"""Render assets/RENotepad.ico, assets/RENotepad-file.ico and docs/icon.png from
the SVG masters beside this script (multi-size .ico, PNG-compressed entries).

Usage: uv run assets/make_icon.py
The icons are committed, so a normal build never runs this.
app-small.svg is for 24 px and less, file-small.svg for 32 px and less.
"""
import struct
from pathlib import Path

import resvg_py

SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
ASSETS = Path(__file__).parent


def render(name, px):
    return bytes(resvg_py.svg_to_bytes(svg_string=(ASSETS / f"{name}.svg").read_text("utf-8"), width=px, height=px))


def write_ico(name, small_max, path):
    blobs = [render(f"{name}-small" if px <= small_max else name, px) for px in SIZES]
    out = struct.pack("<HHH", 0, 1, len(SIZES))
    offset = 6 + 16 * len(SIZES)
    for px, blob in zip(SIZES, blobs):
        w = px if px < 256 else 0
        out += struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    path.write_bytes(out + b"".join(blobs))
    print(f"wrote {path}")


write_ico("app", 24, ASSETS / "RENotepad.ico")
write_ico("file", 32, ASSETS / "RENotepad-file.ico")
(ASSETS.parent / "docs" / "icon.png").write_bytes(render("app", 128))
