#!/usr/bin/env python3
"""PdfCraft JA: make the fork's app icon files from pdfcraft-ja-1024.png.

    python assets/app-icon/make-ja-icons.py

Needs Pillow. Writes pdfcraft.ico and hicolor/<n>x<n>/apps/ai.storyteller.pdfcraft.png beside this file. The
outputs are committed, so building never needs this script. After running it, update the sha256 values in
ATTRIBUTION.toml.

The master is a white rounded tile on a white ground with a soft shadow. The ground and the shadow become
transparent: the tile is a rounded rectangle measured from the picture, plus the part of the blue "JA" ribbon
that folds over the tile's top right corner. The sizes up to 24 px show the letter larger: a closer square about
the letter, with rounded corners of their own.
"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

DIR = Path(__file__).resolve().parent
APP_ID = "ai.storyteller.pdfcraft"
PNG_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
# The tile in the master: its outline runs at 99 and 924 px on each side, with corners of about 168 px.
LEFT, TOP, RIGHT, BOTTOM, RADIUS = 97.5, 97.5, 926.5, 926.5, 168.0
# A square about the tile's centre that also holds the ribbon.
FULL = (78, 78, 946, 946)
# Where the ribbon is: the top right corner.
RIBBON = (560, 40, 1000, 440)
SUPER = 4  # the masks are drawn this many times larger, then scaled down


def rounded(size, box, radius):
    """An antialiased rounded rectangle `box` (in pixels of a `size` square) as a mask."""
    big = Image.new("L", (size * SUPER, size * SUPER), 0)
    scaled = [box[0] * SUPER, box[1] * SUPER, box[2] * SUPER - 1, box[3] * SUPER - 1]
    ImageDraw.Draw(big).rounded_rectangle(scaled, radius=radius * SUPER, fill=255)
    return big.resize((size, size), Image.LANCZOS)


def masters(picture):
    """The picture cut out twice: the whole tile with the ribbon, and a closer square about the letter."""
    r, g, b = picture.split()
    # How coloured each pixel is: the blue artwork is, the white tile and the grey shadow are not.
    colour = ImageChops.subtract(ImageChops.lighter(ImageChops.lighter(r, g), b), ImageChops.darker(ImageChops.darker(r, g), b))
    corner = Image.new("L", picture.size, 0)
    ImageDraw.Draw(corner).rectangle(RIBBON, fill=255)
    ribbon = ImageChops.multiply(colour.point(lambda v: min(255, max(0, (v - 6) * 5))), corner)
    whole = picture.convert("RGBA")
    whole.putalpha(ImageChops.lighter(rounded(picture.size[0], (LEFT, TOP, RIGHT, BOTTOM), RADIUS), ribbon))

    letter = ImageChops.multiply(colour.point(lambda v: 255 if v > 40 else 0), ImageChops.invert(corner)).getbbox()
    cx, cy = round((letter[0] + letter[2]) / 2), round((letter[1] + letter[3]) / 2)
    half = round(max(letter[2] - letter[0], letter[3] - letter[1]) / 2 * 1.10)
    box = (cx - half, cy - half, cx + half, cy + half)
    assert box[0] > LEFT + 4 and box[1] > TOP + 4 and box[2] < RIGHT - 4 and box[3] < BOTTOM - 4, "inside the tile"
    close = picture.crop(box).convert("RGBA")
    side = close.size[0]
    close.putalpha(rounded(side, (0, 0, side, side), side * 0.2))
    return whole.crop(FULL), close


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
