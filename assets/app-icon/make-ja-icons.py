#!/usr/bin/env python3
"""PdfCraft JA: make the fork's app icon files from pdfcraft-ja-1024.png.

    python assets/app-icon/make-ja-icons.py

Needs Pillow. Writes pdfcraft.ico and hicolor/<n>x<n>/apps/ai.storyteller.pdfcraft.png beside this file. The
outputs are committed, so building never needs this script. After running it, update the sha256 values in
ATTRIBUTION.toml.

The master is a white rounded tile on a white ground with a soft shadow. Each icon is a square from inside the
tile, with rounded corners of its own and transparent outside them, so it fills its whole size. The square is as
close about the letter as still shows the "JA" of the ribbon; the sizes up to 24 px, where that cannot be read,
are closer still.
"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

DIR = Path(__file__).resolve().parent
APP_ID = "ai.storyteller.pdfcraft"
PNG_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
# The tile in the master: its outline runs at 99 and 924 px on each side.
LEFT, TOP, RIGHT, BOTTOM = 97.5, 97.5, 926.5, 926.5
# The square that still shows the whole "JA".
WITH_JA = (132, 122, 908, 898)
CORNER = 0.2  # the corners' radius, as a part of the side
# Where the ribbon is: the top right corner.
RIBBON = (560, 40, 1000, 440)
SUPER = 4  # the masks are drawn this many times larger, then scaled down


def cut(picture, box):
    """The square `box` of the picture, with antialiased rounded corners."""
    assert box[0] > LEFT + 4 and box[1] > TOP + 4 and box[2] < RIGHT - 4 and box[3] < BOTTOM - 4, "inside the tile"
    part = picture.crop(box).convert("RGBA")
    side = part.size[0]
    big = Image.new("L", (side * SUPER, side * SUPER), 0)
    ImageDraw.Draw(big).rounded_rectangle([0, 0, side * SUPER - 1, side * SUPER - 1], radius=side * SUPER * CORNER, fill=255)
    part.putalpha(big.resize((side, side), Image.LANCZOS))
    return part


def masters(picture):
    """The picture cut out twice: with the ribbon's "JA", and closer about the letter."""
    r, g, b = picture.split()
    # How coloured each pixel is: the blue artwork is, the white tile and the grey shadow are not.
    colour = ImageChops.subtract(ImageChops.lighter(ImageChops.lighter(r, g), b), ImageChops.darker(ImageChops.darker(r, g), b))
    corner = Image.new("L", picture.size, 0)
    ImageDraw.Draw(corner).rectangle(RIBBON, fill=255)
    letter = ImageChops.multiply(colour.point(lambda v: 255 if v > 40 else 0), ImageChops.invert(corner)).getbbox()
    cx, cy = round((letter[0] + letter[2]) / 2), round((letter[1] + letter[3]) / 2)
    half = round(max(letter[2] - letter[0], letter[3] - letter[1]) / 2 * 1.10)
    return cut(picture, WITH_JA), cut(picture, (cx - half, cy - half, cx + half, cy + half))


def sized(whole, close, n):
    # Premultiplied while scaling, so the transparent ground does not tint the edge.
    small = (close if n <= 24 else whole).convert("RGBa").resize((n, n), Image.LANCZOS).convert("RGBA")
    if n <= 48:
        alpha = small.getchannel("A")
        small = small.filter(ImageFilter.UnsharpMask(radius=0.6, percent=60, threshold=0))
        small.putalpha(alpha)
    buf = io.BytesIO()
    small.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def main():
    picture = Image.open(DIR / "pdfcraft-ja-1024.png").convert("RGB")
    assert picture.size == (1024, 1024), picture.size
    whole, close = masters(picture)
    pngs = {n: sized(whole, close, n) for n in sorted(set(PNG_SIZES + ICO_SIZES))}
    for n in PNG_SIZES:
        (DIR / "hicolor" / f"{n}x{n}" / "apps" / f"{APP_ID}.png").write_bytes(pngs[n])
    # The .ico holds PNG pictures, like the file it replaces.
    offset = 6 + 16 * len(ICO_SIZES)
    entries, body = b"", b""
    for n in ICO_SIZES:
        entries += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(pngs[n]), offset)
        offset += len(pngs[n])
        body += pngs[n]
    (DIR / "pdfcraft.ico").write_bytes(struct.pack("<HHH", 0, 1, len(ICO_SIZES)) + entries + body)


if __name__ == "__main__":
    main()
