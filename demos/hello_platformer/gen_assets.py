# -*- coding: utf-8 -*-
"""Generate hello_platformer demo assets: tiles.png (128x64, 8x4 grid of 16x16 tiles),
hero.png (128x64, 8x4 grid of 16x16 frames, frames 0..15) and bg.png (320x180).
Pure PIL, deterministic."""
import math, os, random
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "assets")
os.makedirs(OUT, exist_ok=True)


def canvas():
    return Image.new("RGBA", (16, 16), (0, 0, 0, 0))


def tl(img, x, y, w, h, c):
    ImageDraw.Draw(img).rectangle([x, y, x + w - 1, y + h - 1], fill=c)


def make_tiles():
    atlas = Image.new("RGBA", (128, 64), (0, 0, 0, 0))
    t = {}

    # 1: grass top
    t[1] = canvas()
    tl(t[1], 0, 0, 16, 4, (95, 208, 104, 255))
    tl(t[1], 0, 0, 16, 1, (150, 235, 140, 255))
    for x in range(0, 16, 4):
        tl(t[1], x + 1, 3, 2, 1, (58, 168, 74, 255))
    tl(t[1], 0, 4, 16, 12, (122, 74, 42, 255))
    tl(t[1], 0, 8, 16, 1, (92, 53, 32, 255))
    tl(t[1], 3, 6, 2, 2, (150, 96, 56, 255))
    tl(t[1], 10, 11, 3, 2, (92, 53, 32, 255))

    # 2: dirt
    t[2] = canvas()
    tl(t[2], 0, 0, 16, 16, (122, 74, 42, 255))
    tl(t[2], 0, 4, 16, 1, (100, 60, 36, 255))
    tl(t[2], 0, 12, 16, 1, (100, 60, 36, 255))
    for (x, y, w, h) in [(2, 2, 3, 2), (9, 6, 4, 2), (4, 10, 3, 2), (11, 13, 3, 2)]:
        tl(t[2], x, y, w, h, (150, 96, 56, 255))

    # 3: stone
    t[3] = canvas()
    tl(t[3], 0, 0, 16, 16, (88, 96, 112, 255))
    for (x, y, w, h) in [(0, 0, 7, 7), (8, 0, 8, 7), (0, 8, 8, 8), (9, 8, 7, 8)]:
        tl(t[3], x + 1, y + 1, w - 2, h - 2, (116, 126, 144, 255))
        tl(t[3], x + 1, y + 1, w - 2, 1, (150, 160, 176, 255))

    # 4: brick wall
    t[4] = canvas()
    tl(t[4], 0, 0, 16, 16, (72, 36, 48, 255))
    for row in range(4):
        y = row * 4
        tl(t[4], 0, y, 16, 1, (120, 62, 78, 255))
        off = 0 if row % 2 == 0 else 4
        for x in range(off, 16, 8):
            tl(t[4], x, y, 1, 4, (120, 62, 78, 255))

    # 5: one-way wooden platform (top 6 px)
    t[5] = canvas()
    tl(t[5], 0, 0, 16, 6, (146, 104, 58, 255))
    tl(t[5], 0, 0, 16, 2, (206, 158, 92, 255))
    tl(t[5], 0, 5, 16, 1, (92, 60, 34, 255))
    for x in (3, 8, 13):
        tl(t[5], x, 2, 1, 3, (92, 60, 34, 255))

    # 6: water
    t[6] = canvas()
    tl(t[6], 0, 0, 16, 16, (40, 130, 200, 200))
    tl(t[6], 0, 0, 16, 2, (130, 220, 255, 235))
    for x in range(0, 16, 4):
        tl(t[6], x + 1, 2, 2, 1, (200, 240, 255, 210))
    tl(t[6], 3, 8, 5, 2, (90, 180, 235, 200))
    tl(t[6], 10, 11, 4, 1, (90, 180, 235, 180))

    # 7: metal plate (lift)
    t[7] = canvas()
    tl(t[7], 0, 0, 16, 16, (70, 84, 100, 255))
    tl(t[7], 1, 1, 14, 14, (104, 120, 140, 255))
    tl(t[7], 1, 1, 14, 2, (166, 188, 212, 255))
    for (x, y) in [(3, 3), (11, 3), (3, 11), (11, 11)]:
        tl(t[7], x, y, 2, 2, (54, 66, 82, 255))
    tl(t[7], 7, 4, 2, 9, (64, 224, 208, 255))

    # 8: flag pole (checkpoint off)
    t[8] = canvas()
    tl(t[8], 7, 1, 2, 15, (150, 162, 180, 255))
    tl(t[8], 5, 1, 6, 2, (200, 214, 230, 255))
    tl(t[8], 9, 3, 5, 4, (150, 162, 180, 255))
    tl(t[8], 5, 14, 6, 2, (110, 120, 138, 255))

    # 9: flag pole lit (checkpoint reached)
    t[9] = canvas()
    tl(t[9], 7, 1, 2, 15, (236, 244, 255, 255))
    tl(t[9], 5, 1, 6, 2, (255, 236, 170, 255))
    tl(t[9], 9, 3, 6, 5, (64, 224, 208, 255))
    tl(t[9], 10, 4, 4, 3, (150, 255, 240, 255))
    tl(t[9], 5, 14, 6, 2, (200, 214, 230, 255))
    for (x, y) in [(2, 2), (13, 1), (3, 9), (13, 11)]:
        tl(t[9], x, y, 1, 1, (255, 244, 190, 255))

    # 10: spark / coin
    t[10] = canvas()
    for (cx, cy, r, c) in [(8, 8, 6, (255, 170, 40, 110)), (8, 8, 4, (255, 210, 80, 230)), (8, 8, 2, (255, 248, 200, 255))]:
        ImageDraw.Draw(t[10]).ellipse([cx - r, cy - r, cx + r, cy + r], fill=c)
    tl(t[10], 7, 2, 2, 12, (255, 235, 160, 120))
    tl(t[10], 2, 7, 12, 2, (255, 235, 160, 120))

    # 11: lamp
    t[11] = canvas()
    tl(t[11], 7, 6, 2, 10, (70, 84, 100, 255))
    tl(t[11], 4, 3, 8, 4, (240, 210, 120, 255))
    tl(t[11], 5, 4, 6, 2, (255, 250, 220, 255))
    tl(t[11], 3, 2, 10, 1, (60, 72, 88, 255))
    ImageDraw.Draw(t[11]).ellipse([1, 1, 14, 12], outline=(255, 220, 120, 110))

    # 12: crate
    t[12] = canvas()
    tl(t[12], 1, 2, 14, 13, (126, 86, 48, 255))
    tl(t[12], 1, 2, 14, 2, (176, 126, 76, 255))
    tl(t[12], 1, 8, 14, 1, (88, 58, 32, 255))
    tl(t[12], 7, 2, 2, 13, (88, 58, 32, 255))
    tl(t[12], 2, 13, 12, 1, (88, 58, 32, 255))

    for idx, img in t.items():
        gx, gy = idx % 8, idx // 8
        atlas.paste(img, (gx * 16, gy * 16))
    atlas.save(os.path.join(OUT, "tiles.png"))
    print("tiles.png", atlas.size)


def hero_frame(bob=0, lx=0, ly=0, rx=0, ry=0, legs_up=False, arms="normal", slash=0.0):
    """16x16 hero frame: pink hair, cyan visor, dark suit, orange scarf."""
    img = canvas()
    b = bob
    # scarf trailing
    tl(img, 3, 9 + b, 3, 2, (255, 150, 60, 255))
    if arms == "run":
        tl(img, 2, 10 + b, 2, 2, (255, 150, 60, 255))
    # legs
    if legs_up:
        tl(img, 5, 13 + b, 2, 2, (26, 32, 48, 255))
        tl(img, 9, 13 + b, 2, 2, (26, 32, 48, 255))
        tl(img, 4, 14 + b, 3, 1, (220, 230, 240, 255))
        tl(img, 9, 14 + b, 3, 1, (220, 230, 240, 255))
    else:
        tl(img, 5 + lx, 13 + ly, 2, 3 - ly, (26, 32, 48, 255))
        tl(img, 9 + rx, 13 + ry, 2, 3 - ry, (26, 32, 48, 255))
        tl(img, 4 + lx, 15, 3, 1, (220, 230, 240, 255))
        tl(img, 9 + rx, 15, 3, 1, (220, 230, 240, 255))
    # torso
    tl(img, 4, 9 + b, 8, 4, (34, 44, 66, 255))
    tl(img, 4, 9 + b, 8, 1, (255, 150, 60, 255))
    tl(img, 6, 10 + b, 2, 2, (64, 224, 208, 255))
    # arms
    if arms == "up":
        tl(img, 3, 8 + b, 2, 3, (28, 36, 54, 255))
        tl(img, 11, 8 + b, 2, 3, (28, 36, 54, 255))
        tl(img, 3, 7 + b, 2, 1, (238, 196, 168, 255))
        tl(img, 11, 7 + b, 2, 1, (238, 196, 168, 255))
    elif arms == "forward":
        tl(img, 11, 10 + b, 4, 2, (28, 36, 54, 255))
        tl(img, 14, 10 + b, 1, 2, (238, 196, 168, 255))
        tl(img, 3, 10 + b, 2, 2, (28, 36, 54, 255))
    elif arms == "run":
        tl(img, 3, 10 + b, 2, 3, (28, 36, 54, 255))
        tl(img, 11, 9 + b, 2, 3, (28, 36, 54, 255))
    else:
        tl(img, 3, 11 + b, 2, 3, (28, 36, 54, 255))
        tl(img, 11, 11 + b, 2, 3, (28, 36, 54, 255))
    # head
    tl(img, 4, 1 + b, 8, 4, (230, 90, 150, 255))
    tl(img, 4, 1 + b, 8, 1, (255, 150, 196, 255))
    tl(img, 5, 5 + b, 6, 4, (238, 196, 168, 255))
    tl(img, 5, 6 + b, 6, 2, (64, 224, 208, 255))
    tl(img, 6, 6 + b, 1, 1, (240, 255, 255, 255))
    # attack slash arc in front
    if slash > 0.0:
        dr = ImageDraw.Draw(img)
        c = (150, 250, 255, 255) if slash > 0.5 else (80, 210, 235, 230)
        dr.arc([8, 5, 17, 15], -70, 50, fill=c, width=2)
        if slash > 0.5:
            dr.arc([10, 7, 17, 14], -60, 40, fill=(255, 255, 255, 240), width=1)
    return img


def make_hero():
    atlas = Image.new("RGBA", (128, 64), (0, 0, 0, 0))
    frames = {
        0: hero_frame(),                                              # idle_a
        1: hero_frame(bob=1, arms="normal"),                           # idle_b
        2: hero_frame(bob=0, lx=-1, rx=1, arms="run"),                 # run_a
        3: hero_frame(bob=1, lx=0, rx=0, arms="run"),                  # run_b
        4: hero_frame(bob=0, lx=1, rx=-1, arms="run"),                 # run_c
        5: hero_frame(bob=1, lx=0, rx=0, arms="run"),                  # run_d
        6: hero_frame(bob=0, legs_up=True, arms="up"),                 # jump
        7: hero_frame(bob=0, arms="forward", slash=0.4),               # attack_a
        8: hero_frame(bob=0, arms="forward", slash=0.9),               # attack_b
        9: hero_frame(bob=0, arms="forward", slash=0.5),               # attack_c
        10: hero_frame(bob=1, legs_up=True, arms="up"),                # reserve
        11: hero_frame(bob=0, lx=1, rx=0, ly=1, arms="normal"),        # reserve
        12: hero_frame(bob=0),                                         # reserve
        13: hero_frame(bob=1),                                         # reserve
        14: hero_frame(bob=0),                                         # reserve
        15: hero_frame(bob=0),                                         # reserve
    }
    for idx, img in frames.items():
        gx, gy = idx % 8, idx // 8
        atlas.paste(img, (gx * 16, gy * 16))
    atlas.save(os.path.join(OUT, "hero.png"))
    print("hero.png", atlas.size)


def make_bg():
    W, H = 320, 180
    img = Image.new("RGB", (W, H), (8, 10, 30))
    px = img.load()
    for y in range(H):
        t = y / (H - 1)
        if t < 0.55:
            k = t / 0.55
            c = (int(8 + 18 * k), int(10 + 22 * k), int(30 + 60 * k))
        else:
            k = (t - 0.55) / 0.45
            c = (int(26 + 70 * k), int(32 + 40 * k), int(90 + 60 * k))
        for x in range(W):
            px[x, y] = c
    dr = ImageDraw.Draw(img, "RGBA")
    rnd = random.Random(20261226)
    for _ in range(150):
        x, y = rnd.randrange(W), rnd.randrange(0, 118)
        b = rnd.randrange(120, 255)
        dr.point((x, y), fill=(b, b, min(255, b + 20)))
    for band, col in [(0.26, (60, 220, 200, 30)), (0.40, (120, 90, 240, 28))]:
        pts = []
        for x in range(0, W + 1, 8):
            y = int(H * band + math.sin(x * 0.032 + band * 10) * 9 + math.sin(x * 0.011) * 12)
            pts.append((x, y))
        dr.line(pts, fill=col, width=9)
    # moon
    dr.ellipse([250, 16, 290, 56], fill=(236, 232, 204, 245))
    dr.ellipse([260, 24, 284, 48], fill=(248, 246, 226, 120))
    dr.ellipse([258, 20, 266, 28], fill=(214, 208, 180, 160))
    dr.ellipse([274, 36, 282, 44], fill=(214, 208, 180, 160))
    # distant skyline
    rnd = random.Random(91)
    for layer, base, col, hmin, hmax in [(0, 130, (20, 26, 58, 255), 22, 70), (1, 148, (12, 16, 40, 255), 18, 52)]:
        x = 0
        while x < W:
            w = rnd.randrange(14, 32)
            h = rnd.randrange(hmin, hmax)
            dr.rectangle([x, base - h, x + w, H], fill=col)
            for wy in range(base - h + 5, base - 2, 7):
                for wx in range(x + 3, x + w - 3, 6):
                    if rnd.random() < 0.35:
                        wc = (255, 214, 120, 230) if layer == 0 else (90, 220, 230, 230)
                        dr.rectangle([wx, wy, wx + 2, wy + 3], fill=wc)
            x += w + rnd.randrange(1, 4)
    dr.rectangle([0, 168, W, H], fill=(10, 14, 30, 255))
    img.save(os.path.join(OUT, "bg.png"))
    print("bg.png", img.size)


if __name__ == "__main__":
    make_tiles()
    make_hero()
    make_bg()
