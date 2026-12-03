#!/usr/bin/env python3
"""Regenerate every app icon and the brand logo from assets/logo-source.png.

    python3 scripts/make-icons.py

The source artwork is the full brand logo: the nut emblem above the
"NUTSHELL" wordmark, on a flat light-grey canvas. The grey area connected to
the canvas edges is the background: it becomes transparent, and pixels at
its border, which were blended over that grey, get partial alpha with their
colour un-blended. Pixels lighter than the grey there are sharpening halo
and are dropped, so no white fringe shows on dark backgrounds.

App icons use the emblem alone (the wordmark is unreadable at icon sizes),
centred on a square canvas with a small margin.

Outputs (all committed, so a build needs only the repository):
  assets/icon-1024.png                  master emblem, RGBA
  assets/icons/<n>x<n>.png, icon.png    Linux hicolor sizes (build-deb.sh)
  assets/icons/Square*Logo.png, StoreLogo.png
  assets/icons/icon.ico                 Windows exe + installer
  assets/icons/icon.icns                macOS
  crates/nutshell/ui/logo.png           window, tray and in-app logo (Slint)
  docs/assets/logo.png, logo-dark.png   full logo with wordmark (README),
                                        light and dark pages
  docs/assets/banner.svg                its embedded emblem is replaced

Needs Pillow (python3-pil). Not used at build time.
"""
import base64
import io
import re
from collections import deque
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets/logo-source.png"
ICONS = ROOT / "assets/icons"

BG_TOLERANCE = 8  # max channel difference from the canvas grey still counted as background
EDGE_BAND = 3  # pixels this close to the background get un-blended
MARGIN = 0.04  # emblem margin on the square icon canvas, as a fraction of its size
WORDMARK_ON_DARK = (243, 214, 186)  # the emblem's cream, for logo-dark.png


def knock_out_background(img: Image.Image) -> Image.Image:
    rgb = img.convert("RGB")
    w, h = rgb.size
    px = rgb.load()
    bg_colour = px[0, 0]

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
        if bg[i] or max(abs(a - b) for a, b in zip(px[x, y], bg_colour)) > BG_TOLERANCE:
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

    mask = Image.frombytes("L", (w, h), bytes(v * 255 for v in bg))
    near = mask.filter(ImageFilter.MaxFilter(2 * EDGE_BAND + 1)).load()

    out = Image.new("RGBA", (w, h))
    op = out.load()
    for y in range(h):
        for x in range(w):
            c = px[x, y]
            if bg[y * w + x]:
                op[x, y] = (0, 0, 0, 0)
            elif near[x, y]:
                # c = a * colour + (1 - a) * bg: the darkening sets a lower
                # bound on a; brighter-than-background pixels are halo.
                a = max(max(0, b - v) / b for v, b in zip(c, bg_colour))
                if a <= 0.03:
                    op[x, y] = (0, 0, 0, 0)
                else:
                    col = tuple(max(0, min(255, round((v - b) / a + b))) for v, b in zip(c, bg_colour))
                    op[x, y] = col + (round(a * 255),)
            else:
                op[x, y] = c + (255,)
    return out


def emblem_bottom(logo: Image.Image) -> int:
    """First empty row below the emblem (the gap above the wordmark)."""
    alpha = logo.getchannel("A")
    w, h = logo.size
    rows = [alpha.crop((0, y, w, y + 1)).getbbox() is not None for y in range(h)]
    top = rows.index(True)
    return rows.index(False, top) if False in rows[top:] else h


def emblem(logo: Image.Image) -> Image.Image:
    """The first block of rows with content: everything above the wordmark."""
    part = logo.crop((0, 0, logo.width, emblem_bottom(logo)))
    return part.crop(part.getbbox())


def squared(img: Image.Image) -> Image.Image:
    w, h = img.size
    side = max(w, h)
    side += 2 * round(side * MARGIN)
    out = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    out.paste(img, ((side - w) // 2, (side - h) // 2), img)
    return out


def resized(master: Image.Image, n: int, m: int | None = None) -> Image.Image:
    # Resample in premultiplied space so transparent edges don't darken.
    return master.convert("RGBa").resize((n, m or n), Image.LANCZOS).convert("RGBA")


def png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=True)
    return buf.getvalue()


def main():
    logo = knock_out_background(Image.open(SRC))
    logo = logo.crop(logo.getbbox())
    m1024 = resized(squared(emblem(logo)), 1024)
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

    # Full logo for the README, 640 px wide, and a variant for dark pages
    # whose dark-brown wordmark is drawn in the emblem's cream instead.
    w, h = logo.size
    full = resized(logo, 640, round(640 * h / w))
    full.save(ROOT / "docs/assets/logo.png", optimize=True)
    dark = full.copy()
    words_top = round(emblem_bottom(logo) * full.height / h)
    px = dark.load()
    for y in range(words_top, dark.height):
        for x in range(dark.width):
            r, g, b, a = px[x, y]
            if a and r + g + b < 360:
                px[x, y] = (WORDMARK_ON_DARK + (a,))
    dark.save(ROOT / "docs/assets/logo-dark.png", optimize=True)

    # The banner embeds the emblem as a data URI.
    banner = ROOT / "docs/assets/banner.svg"
    data = base64.b64encode(png_bytes(resized(m1024, 168))).decode()
    svg, n = re.subn(r'xlink:href="data:image/png;base64,[^"]*"', f'xlink:href="data:image/png;base64,{data}"', banner.read_text(), count=1)
    if n:
        banner.write_text(svg)
    print("icons written")


if __name__ == "__main__":
    main()
