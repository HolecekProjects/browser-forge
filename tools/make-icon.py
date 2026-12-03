#!/usr/bin/env python3
"""Draws the Browser Forge icon and writes crates/gui/assets/browser-forge.ico.

The picture: a browser window (title bar with three dots) holding two setting sliders, white on
a rounded square in the app's accent blue. Every size is drawn at 16x and scaled down; the small
sizes (32 px and below) use a simpler variant with thicker strokes and one slider, so they stay
readable on the taskbar.

    python tools/make-icon.py            # writes the .ico
    python tools/make-icon.py --preview  # also writes a preview sheet to the path given after it

Needs Pillow.
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "gui" / "assets" / "browser-forge.ico"
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]

TOP = (0x4C, 0xC2, 0xFF)  # the dark theme's accent
BOTTOM = (0x00, 0x5F, 0xB8)  # the light theme's accent
WHITE = (0xFF, 0xFF, 0xFF, 0xFF)
KNOB = (0x00, 0x5F, 0xB8, 0xFF)


def draw(size: int) -> Image.Image:
    small = size <= 32
    s = 16  # supersampling
    n = size * s
    u = n / 64  # one unit of a 64-unit grid

    # Background: rounded square with a vertical gradient.
    grad = Image.new("RGBA", (n, n))
    gd = ImageDraw.Draw(grad)
    for y in range(n):
        t = y / (n - 1)
        c = tuple(round(TOP[i] + (BOTTOM[i] - TOP[i]) * t) for i in range(3))
        gd.line([(0, y), (n, y)], fill=c + (255,))
    mask = Image.new("L", (n, n), 0)
    pad = (1 if small else 2) * u
    ImageDraw.Draw(mask).rounded_rectangle(
        [pad, pad, n - pad, n - pad], radius=14 * u, fill=255
    )
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)

    # Browser window: outline, title bar, three dots.
    if small:
        x0, y0, x1, y1 = 9 * u, 11 * u, 55 * u, 53 * u
        stroke = 4.5 * u
    else:
        x0, y0, x1, y1 = 11 * u, 12 * u, 53 * u, 52 * u
        stroke = 3.5 * u
    d.rounded_rectangle([x0, y0, x1, y1], radius=6 * u, outline=WHITE, width=round(stroke))
    bar = y0 + (11 if small else 10) * u
    d.rounded_rectangle([x0, y0, x1, bar], radius=6 * u, fill=WHITE)
    d.rectangle([x0, y0 + 6 * u, x1, bar], fill=WHITE)
    if not small:
        r = 1.6 * u
        cy = (y0 + bar) / 2
        for i in range(3):
            cx = x0 + (6 + i * 5) * u
            d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=KNOB)

    # A slider: a track and a knob with a white ring.
    def slider(y: float, knob_x: float, track_w: float, knob_r: float) -> None:
        d.rounded_rectangle(
            [x0 + 7 * u, y - track_w / 2, x1 - 7 * u, y + track_w / 2],
            radius=track_w / 2,
            fill=WHITE,
        )
        ring = knob_r + (1.6 if small else 2.0) * u
        d.ellipse([knob_x - ring, y - ring, knob_x + ring, y + ring], fill=WHITE)
        d.ellipse([knob_x - knob_r, y - knob_r, knob_x + knob_r, y + knob_r], fill=KNOB)

    if small:
        slider((bar + y1) / 2, x0 + 27 * u, 5 * u, 5 * u)
    else:
        slider(bar + 9 * u, x0 + 27 * u, 3 * u, 3.2 * u)
        slider(bar + 19 * u, x0 + 14 * u, 3 * u, 3.2 * u)

    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    images = {sz: draw(sz) for sz in SIZES}
    images[256].save(
        OUT,
        format="ICO",
        sizes=[(sz, sz) for sz in SIZES],
        append_images=[images[sz] for sz in SIZES if sz != 256],
    )
    print(f"wrote {OUT.relative_to(ROOT)} ({', '.join(map(str, SIZES))} px)")
    if "--preview" in sys.argv:
        dest = Path(sys.argv[sys.argv.index("--preview") + 1])
        sheet = Image.new("RGBA", (sum(SIZES) + 10 * len(SIZES), 256), (32, 32, 32, 255))
        x = 0
        for sz in SIZES:
            sheet.paste(images[sz], (x, 0), images[sz])
            x += sz + 10
        sheet.save(dest)
        print(f"wrote {dest}")


if __name__ == "__main__":
    main()
