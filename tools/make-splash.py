#!/usr/bin/env python3
"""Make the background of the BIOS boot menu (syslinux), 640x480.

The fjord wallpaper, blurred and darkened so the menu text stays readable, with the ValkyrieOS
logo and name at the top where the menu leaves room.

    python3 tools/make-splash.py        # rewrites iso/syslinux/splash.png

Needs Pillow and rsvg-convert (librsvg), and the Noto Sans font. build-iso.sh copies the result
into the profile; it does not run this.
"""

import subprocess
import sys
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw, ImageEnhance, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
WALLPAPER = ROOT / "iso/airootfs/usr/share/backgrounds/valkyrieos/fjord-aurora.jpg"
LOGO = ROOT / "iso/airootfs/etc/calamares/branding/valkyrieos/valkyrie-logo.svg"
FONT = "/usr/share/fonts/noto/NotoSans-Bold.ttf"
OUT = ROOT / "iso/syslinux/splash.png"
W, H = 640, 480


def main() -> int:
    picture = Image.open(WALLPAPER).convert("RGB")
    # Fill 640x480 without stretching: scale to cover, then crop the middle.
    scale = max(W / picture.width, H / picture.height)
    picture = picture.resize((round(picture.width * scale), round(picture.height * scale)), Image.LANCZOS)
    left, top = (picture.width - W) // 2, (picture.height - H) // 2
    picture = picture.crop((left, top, left + W, top + H))
    picture = picture.filter(ImageFilter.GaussianBlur(3))
    picture = ImageEnhance.Brightness(picture).enhance(0.45)

    logo_png = subprocess.run(
        ["rsvg-convert", "-w", "72", "-h", "72", str(LOGO)], check=True, capture_output=True
    ).stdout
    logo = Image.open(BytesIO(logo_png)).convert("RGBA")

    draw = ImageDraw.Draw(picture)
    font = ImageFont.truetype(FONT, 40)
    text = "ValkyrieOS"
    text_w = draw.textlength(text, font=font)
    gap = 18
    x = round((W - (logo.width + gap + text_w)) / 2)
    y = 48
    picture.paste(logo, (x, y), logo)
    # Centre the name on the logo; the font's box includes room above the capitals.
    box = draw.textbbox((0, 0), text, font=font)
    text_y = y + (logo.height - (box[3] - box[1])) // 2 - box[1]
    draw.text((x + logo.width + gap, text_y), text, font=font, fill="#ECEFF4")

    OUT.parent.mkdir(parents=True, exist_ok=True)
    picture.save(OUT, optimize=True)
    print(f"wrote {OUT.relative_to(ROOT)} ({OUT.stat().st_size // 1024} KiB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
