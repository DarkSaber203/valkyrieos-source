#!/usr/bin/env python3
"""Generate bundled Nordic profile avatars for ValkyrieOS (256x256 PNGs, 4x supersampled)."""

import math
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent.parent / "iso/airootfs/usr/share/valkyrieos/avatars"
S = 1024  # render at 4x, downsample to 256x256 with Lanczos for crisp anti-aliasing
FINAL = 256


def lerp(a, b, t):
    return int(round(a + (b - a) * t))


def vgrad(top, bot):
    img = Image.new("RGBA", (S, S))
    px = img.load()
    for y in range(S):
        t = y / (S - 1)
        c = (lerp(top[0], bot[0], t), lerp(top[1], bot[1], t), lerp(top[2], bot[2], t), 255)
        for x in range(S):
            px[x, y] = c
    return img


def radial_glow(base, cx, cy, radius, color, strength=0.65):
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    steps = 36
    for i in range(steps, 0, -1):
        r = radius * (i / steps)
        alpha = int(255 * strength * ((1 - i / steps) ** 1.8) / (steps / 4.5))
        alpha = max(0, min(255, alpha))
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=(*color, alpha))
    return Image.alpha_composite(base, layer)


def save(img, name):
    OUT.mkdir(parents=True, exist_ok=True)
    img.convert("RGB").resize((FINAL, FINAL), Image.Resampling.LANCZOS).save(OUT / name, optimize=True)


def make_valkyrie():
    img = vgrad((13, 18, 28), (28, 42, 56))
    img = radial_glow(img, S * 0.5, S * 0.44, S * 0.48, (136, 192, 208), 0.55)
    d = ImageDraw.Draw(img)
    # ValkyrieOS V-wing mark
    wing = [
        (210, 290), (450, 620), (512, 505), (574, 620), (814, 290),
        (690, 290), (512, 760), (334, 290),
    ]
    d.polygon(wing, fill=(136, 192, 208, 255))
    d.line([(380, 290), (512, 550), (644, 290)], fill=(236, 239, 244, 255), width=26, joint="curve")
    save(img, "01-valkyrie.png")


def make_aurora():
    img = vgrad((10, 16, 28), (18, 38, 46))
    # Soft aurora ribbons
    ribbon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    rd = ImageDraw.Draw(ribbon)
    for offset, col, w in [
        (-90, (163, 190, 140, 170), 110),
        (0, (136, 192, 208, 190), 120),
        (95, (180, 142, 173, 140), 95),
    ]:
        pts = []
        for i in range(40):
            x = int(S * i / 39)
            y = int(S * 0.44 + offset + math.sin(i * 0.28 + offset * 0.02) * 110 - i * 3)
            pts.append((x, y))
        rd.line(pts, fill=col, width=w, joint="curve")
    ribbon = ribbon.filter(ImageFilter.GaussianBlur(38))
    img = Image.alpha_composite(img, ribbon)
    d = ImageDraw.Draw(img)
    # Stars
    for sx, sy, sr in [(190, 180, 7), (320, 140, 5), (710, 160, 8), (820, 250, 5), (540, 120, 6), (260, 290, 4)]:
        d.ellipse((sx - sr, sy - sr, sx + sr, sy + sr), fill=(236, 239, 244, 220))
    # Mountain ridge
    d.polygon([(0, S), (0, 720), (240, 590), (460, 710), (740, 560), (S, 680), (S, S)], fill=(13, 17, 24, 255))
    d.polygon([(0, S), (0, 790), (310, 700), (620, 780), (880, 690), (S, 760), (S, S)], fill=(9, 12, 18, 255))
    save(img, "02-aurora.png")


def make_glacier():
    img = vgrad((22, 34, 52), (64, 96, 124))
    img = radial_glow(img, S * 0.72, S * 0.25, S * 0.28, (236, 239, 244), 0.5)
    d = ImageDraw.Draw(img)
    # Moon
    d.ellipse((650, 170, 790, 310), fill=(236, 239, 244, 240))
    # Back peak
    d.polygon([(120, S), (460, 340), (820, S)], fill=(46, 62, 82, 255))
    d.polygon([(460, 340), (380, 490), (470, 465), (535, 510), (570, 470)], fill=(216, 222, 233, 245))
    # Front peaks
    d.polygon([(-40, S), (280, 470), (620, S)], fill=(26, 36, 50, 255))
    d.polygon([(280, 470), (220, 585), (295, 560), (350, 600)], fill=(180, 206, 222, 235))
    d.polygon([(460, S), (760, 440), (1080, S)], fill=(20, 28, 40, 255))
    d.polygon([(760, 440), (695, 565), (765, 540), (835, 585)], fill=(229, 233, 240, 240))
    save(img, "03-glacier.png")


def make_pine():
    img = vgrad((16, 32, 42), (46, 86, 94))
    img = radial_glow(img, S * 0.5, S * 0.36, S * 0.42, (143, 188, 187), 0.55)
    d = ImageDraw.Draw(img)
    d.ellipse((420, 220, 604, 404), fill=(235, 239, 244, 235))
    # Distant mist trees
    def tree(cx, base_y, h, w, col):
        for i in range(4):
            ty = base_y - h + i * (h * 0.22)
            tw = w * (0.42 + i * 0.22)
            d.polygon([(cx, ty), (cx - tw, ty + h * 0.38), (cx + tw, ty + h * 0.38)], fill=col)
        d.rectangle((cx - w * 0.1, base_y - h * 0.12, cx + w * 0.1, base_y), fill=col)

    d.rectangle((0, 740, S, S), fill=(15, 26, 34, 255))
    for cx, h, w in [(160, 310, 95), (340, 360, 105), (690, 340, 100), (860, 290, 90)]:
        tree(cx, 780, h, w, (26, 48, 58, 255))
    for cx, h, w in [(240, 390, 115), (512, 430, 130), (790, 370, 115)]:
        tree(cx, 860, h, w, (13, 22, 30, 255))
    d.rectangle((0, 840, S, S), fill=(11, 18, 24, 255))
    save(img, "04-pine.png")


def make_compass():
    img = vgrad((16, 20, 30), (30, 38, 54))
    img = radial_glow(img, S * 0.5, S * 0.5, S * 0.44, (136, 192, 208), 0.45)
    d = ImageDraw.Draw(img)
    cx = cy = S // 2
    d.ellipse((cx - 320, cy - 320, cx + 320, cy + 320), outline=(136, 192, 208, 120), width=14)
    d.ellipse((cx - 255, cy - 255, cx + 255, cy + 255), outline=(236, 239, 244, 65), width=6)
    # Minor diagonal points
    for ang in (45, 135, 225, 315):
        rad = math.radians(ang)
        p1 = (cx + math.cos(rad) * 235, cy + math.sin(rad) * 235)
        p2 = (cx + math.cos(rad + 0.55) * 62, cy + math.sin(rad + 0.55) * 62)
        p3 = (cx + math.cos(rad - 0.55) * 62, cy + math.sin(rad - 0.55) * 62)
        d.polygon([p1, p2, (cx, cy), p3], fill=(129, 161, 193, 230))
    # Major cardinal points
    for ang, col in [(270, (236, 239, 244, 255)), (90, (136, 192, 208, 255)), (0, (143, 188, 187, 255)), (180, (143, 188, 187, 255))]:
        rad = math.radians(ang)
        p1 = (cx + math.cos(rad) * 335, cy + math.sin(rad) * 335)
        p2 = (cx + math.cos(rad + 0.45) * 78, cy + math.sin(rad + 0.45) * 78)
        p3 = (cx + math.cos(rad - 0.45) * 78, cy + math.sin(rad - 0.45) * 78)
        d.polygon([p1, p2, (cx, cy), p3], fill=col)
    d.ellipse((cx - 36, cy - 36, cx + 36, cy + 36), fill=(16, 20, 30, 255), outline=(236, 239, 244, 255), width=12)
    save(img, "05-compass.png")


def make_ember():
    img = vgrad((42, 24, 38), (208, 135, 112))
    img = radial_glow(img, S * 0.5, S * 0.54, S * 0.42, (235, 203, 139), 0.72)
    d = ImageDraw.Draw(img)
    # Sun disc
    d.ellipse((352, 340, 672, 660), fill=(235, 203, 139, 245))
    # Ridges
    d.polygon([(0, S), (0, 620), (220, 540), (470, 650), (760, 520), (S, 610), (S, S)], fill=(54, 34, 46, 255))
    d.polygon([(0, S), (0, 720), (340, 630), (650, 740), (920, 640), (S, 700), (S, S)], fill=(24, 18, 26, 255))
    save(img, "06-ember.png")


def make_fjord():
    img = vgrad((18, 26, 44), (48, 76, 108))
    img = radial_glow(img, S * 0.5, S * 0.34, S * 0.34, (136, 192, 208), 0.45)
    d = ImageDraw.Draw(img)
    # Crescent moon
    d.ellipse((420, 180, 620, 380), fill=(236, 239, 244, 240))
    d.ellipse((475, 155, 675, 355), fill=(27, 42, 64, 255))
    # Layered smooth waves
    for base_y, amp, phase, col in [
        (580, 44, 0.0, (76, 114, 144, 255)),
        (670, 48, 1.5, (46, 74, 102, 255)),
        (765, 42, 3.0, (28, 46, 68, 255)),
        (855, 36, 4.4, (16, 24, 36, 255)),
    ]:
        pts = [(0, S)]
        for i in range(60):
            x = int(S * i / 59)
            y = int(base_y + math.sin(i * 0.22 + phase) * amp)
            pts.append((x, y))
        pts.append((S, S))
        d.polygon(pts, fill=col)
    save(img, "07-fjord.png")


def make_nebula():
    img = vgrad((18, 16, 32), (38, 28, 56))
    img = radial_glow(img, S * 0.42, S * 0.46, S * 0.46, (180, 142, 173), 0.6)
    img = radial_glow(img, S * 0.62, S * 0.56, S * 0.42, (136, 192, 208), 0.52)
    d = ImageDraw.Draw(img)
    cx = cy = S // 2
    # Planet + ring
    d.ellipse((cx - 175, cy - 175, cx + 175, cy + 175), fill=(46, 52, 74, 255))
    d.ellipse((cx - 165, cy - 165, cx + 130, cy + 130), fill=(136, 192, 208, 120))
    ring = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    rd = ImageDraw.Draw(ring)
    rd.ellipse((cx - 340, cy - 95, cx + 340, cy + 95), outline=(236, 239, 244, 210), width=24)
    rd.ellipse((cx - 290, cy - 72, cx + 290, cy + 72), outline=(180, 142, 173, 180), width=14)
    ring = ring.rotate(-22, resample=Image.Resampling.BICUBIC, center=(cx, cy))
    img = Image.alpha_composite(img, ring)
    d = ImageDraw.Draw(img)
    for sx, sy, sr in [(180, 220, 8), (820, 190, 9), (260, 790, 7), (780, 760, 6), (620, 160, 5), (160, 560, 5)]:
        d.ellipse((sx - sr, sy - sr, sx + sr, sy + sr), fill=(236, 239, 244, 230))
    save(img, "08-nebula.png")


if __name__ == "__main__":
    make_valkyrie()
    make_aurora()
    make_glacier()
    make_pine()
    make_compass()
    make_ember()
    make_fjord()
    make_nebula()
    print(f"Generated 8 avatars in {OUT}")
