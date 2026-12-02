#!/usr/bin/env python3
"""Regenerate every app icon from assets/icon-source.png.

    python3 scripts/make-icons.py

The source artwork is a rounded tile on an opaque black canvas. The black
area connected to the canvas edges is the background: it becomes transparent,
with the tile's anti-aliased edge turned into partial alpha. Proportions are
kept (the tile is not cropped or re-padded).

Outputs (all committed, so a build needs only the repository):
  assets/icon-1024.png                  master, RGBA
  assets/icons/<n>x<n>.png, icon.png    Linux hicolor sizes (build-deb.sh)
  assets/icons/Square*Logo.png, StoreLogo.png
  assets/icons/icon.ico                 Windows exe + installer
  assets/icons/icon.icns                macOS
  crates/nutshell/ui/logo.png           window, tray and in-app logo (Slint)

Needs Pillow (python3-pil). Not used at build time.
"""
from collections import deque
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/icon-source.png"
ICONS = ROOT / "assets/icons"

BG_MAX = 10  # a pixel this dark (max channel) next to the background is background


def knock_out_background(img: Image.Image) -> Image.Image:
    rgb = img.convert("RGB")
    w, h = rgb.size
    px = rgb.load()
    bg = bytearray(w * h)  # 1 = background
    q = deque()
    for x in range(w):
        q.append((x, 0))
        q.append((x, h - 1))
    for y in range(h):
        q.append((0, y))
        q.append((w - 1, y))
    while q:
        x, y = q.popleft()
        i = y * w + x
        if bg[i] or max(px[x, y]) > BG_MAX:
            continue
        bg[i] = 1
        if x > 0:
            q.append((x - 1, y))
        if x < w - 1:
            q.append((x + 1, y))
        if y > 0:
            q.append((x, y - 1))
        if y < h - 1:
            q.append((x, y + 1))

    out = Image.new("RGBA", (w, h))
    op = out.load()
    for y in range(h):
        for x in range(w):
            i = y * w + x
            r, g, b = px[x, y]
            if bg[i]:
                op[x, y] = (0, 0, 0, 0)
                continue
            # Edge pixels were blended over black: recover coverage from the
            # nearest interior colour and un-premultiply.
            edge = (x > 0 and bg[i - 1]) or (x < w - 1 and bg[i + 1]) or (y > 0 and bg[i - w]) or (y < h - 1 and bg[i + w])
            if edge:
                ref = interior_colour(px, bg, x, y, w, h)
                a = min(1.0, max(r, g, b) / max(1, max(ref)))
                if a <= 0:
                    op[x, y] = (0, 0, 0, 0)
                else:
                    op[x, y] = (min(255, round(r / a)), min(255, round(g / a)), min(255, round(b / a)), round(a * 255))
            else:
                op[x, y] = (r, g, b, 255)
    return out


def interior_colour(px, bg, x, y, w, h):
    # Step away from the background a few pixels to find solid tile colour.
    best = px[x, y]
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)):
        nx, ny = x + 3 * dx, y + 3 * dy
        if 0 <= nx < w and 0 <= ny < h and not bg[ny * w + nx]:
            c = px[nx, ny]
            if max(c) > max(best):
                best = c
    return best


def resized(master: Image.Image, n: int) -> Image.Image:
    # Resample in premultiplied space so transparent edges don't darken.
    return master.convert("RGBa").resize((n, n), Image.LANCZOS).convert("RGBA")


def main():
    master = knock_out_background(Image.open(SRC))
    m1024 = resized(master, 1024)
    m1024.save(ROOT / "assets/icon-1024.png", optimize=True)

    sizes = {
        "16x16.png": 16, "24x24.png": 24, "32x32.png": 32, "48x48.png": 48, "64x64.png": 64,
        "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512,
        "Square30x30Logo.png": 30, "Square44x44Logo.png": 44, "Square71x71Logo.png": 71,
        "Square89x89Logo.png": 89, "Square107x107Logo.png": 107, "Square142x142Logo.png": 142,
        "Square150x150Logo.png": 150, "Square284x284Logo.png": 284, "Square310x310Logo.png": 310,
        "StoreLogo.png": 50,
    }
    for name, n in sizes.items():
        resized(m1024, n).save(ICONS / name, optimize=True)

    ico_sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    resized(m1024, 256).save(ICONS / "icon.ico", sizes=[(n, n) for n in ico_sizes])
    m1024.save(ICONS / "icon.icns")
    resized(m1024, 128).save(ROOT / "crates/nutshell/ui/logo.png", optimize=True)
    print("icons written")


if __name__ == "__main__":
    main()
