# -*- coding: utf-8 -*-
"""Generate hello_2d demo assets: 128x64 pixel-art atlas (8x4 tiles of 16x16) and
a 320x180 parallax background. Pure PIL, deterministic."""
import math, os, random
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "demos", "hello_2d", "assets")
os.makedirs(OUT, exist_ok=True)


def tile_canvas():
    return Image.new("RGBA", (16, 16), (0, 0, 0, 0))


def tl(img, x, y, w, h, c):
    ImageDraw.Draw(img).rectangle([x, y, x + w - 1, y + h - 1], fill=c)


def make_atlas():
    atlas = Image.new("RGBA", (128, 64), (0, 0, 0, 0))
    tiles = {}

    # 1: grass top
    t = tile_canvas()
    tl(t, 0, 0, 16, 4, (95, 208, 104, 255))
    tl(t, 0, 0, 16, 1, (150, 235, 140, 255))
    for x in range(0, 16, 4):
        tl(t, x + 1, 3, 2, 1, (58, 168, 74, 255))
    tl(t, 0, 4, 16, 12, (122, 74, 42, 255))
    tl(t, 0, 8, 16, 1, (92, 53, 32, 255))
    tl(t, 3, 6, 2, 2, (150, 96, 56, 255))
    tl(t, 10, 11, 3, 2, (92, 53, 32, 255))
    tiles[1] = t

    # 2: dirt
    t = tile_canvas()
    tl(t, 0, 0, 16, 16, (122, 74, 42, 255))
    tl(t, 0, 4, 16, 1, (100, 60, 36, 255))
    tl(t, 0, 12, 16, 1, (100, 60, 36, 255))
    for (x, y, w, h) in [(2, 2, 3, 2), (9, 6, 4, 2), (4, 10, 3, 2), (11, 13, 3, 2)]:
        tl(t, x, y, w, h, (150, 96, 56, 255))
    tiles[2] = t

    # 3: stone
    t = tile_canvas()
    tl(t, 0, 0, 16, 16, (88, 96, 112, 255))
    for (x, y, w, h) in [(0, 0, 7, 7), (8, 0, 8, 7), (0, 8, 8, 8), (9, 8, 7, 8)]:
        tl(t, x + 1, y + 1, w - 2, h - 2, (116, 126, 144, 255))
        tl(t, x + 1, y + 1, w - 2, 1, (150, 160, 176, 255))
    tiles[3] = t

    # 4: dark brick wall
    t = tile_canvas()
    tl(t, 0, 0, 16, 16, (32, 40, 58, 255))
    for row in range(4):
        y = row * 4
        tl(t, 0, y, 16, 1, (52, 64, 88, 255))
        off = 0 if row % 2 == 0 else 4
        for x in range(off, 16, 8):
            tl(t, x, y, 1, 4, (52, 64, 88, 255))
    tiles[4] = t

    # 5: one-way wooden platform (top 6 px solid, rest transparent)
    t = tile_canvas()
    tl(t, 0, 0, 16, 6, (146, 104, 58, 255))
    tl(t, 0, 0, 16, 2, (196, 148, 84, 255))
    tl(t, 0, 5, 16, 1, (92, 60, 34, 255))
    for x in (3, 8, 13):
        tl(t, x, 2, 1, 3, (92, 60, 34, 255))
    tiles[5] = t

    # 6: water (semi-transparent)
    t = tile_canvas()
    tl(t, 0, 0, 16, 16, (40, 130, 200, 190))
    tl(t, 0, 0, 16, 2, (130, 220, 255, 230))
    for x in range(0, 16, 4):
        tl(t, x + 1, 2, 2, 1, (200, 240, 255, 200))
    tl(t, 4, 8, 5, 1, (90, 180, 230, 200))
    tl(t, 9, 12, 4, 1, (90, 180, 230, 200))
    tiles[6] = t

    # 7: metal plate
    t = tile_canvas()
    tl(t, 0, 0, 16, 16, (70, 84, 100, 255))
    tl(t, 1, 1, 14, 14, (104, 120, 140, 255))
    tl(t, 1, 1, 14, 2, (150, 170, 190, 255))
    for (x, y) in [(3, 3), (11, 3), (3, 11), (11, 11)]:
        tl(t, x, y, 2, 2, (54, 66, 82, 255))
    tiles[7] = t

    # 8: hero (16x16): pink hair, visor, dark suit, orange scarf
    t = tile_canvas()
    tl(t, 4, 1, 8, 4, (230, 90, 150, 255))          # hair
    tl(t, 4, 1, 8, 1, (255, 150, 196, 255))
    tl(t, 5, 5, 6, 4, (238, 196, 168, 255))         # face
    tl(t, 5, 6, 6, 2, (64, 224, 208, 255))          # visor
    tl(t, 6, 6, 1, 1, (240, 255, 255, 255))
    tl(t, 4, 9, 8, 4, (34, 44, 66, 255))            # jacket
    tl(t, 4, 9, 8, 1, (255, 150, 60, 255))          # scarf
    tl(t, 3, 9, 1, 2, (255, 150, 60, 255))
    tl(t, 6, 10, 2, 2, (64, 224, 208, 255))         # chest light
    tl(t, 3, 11, 2, 3, (28, 36, 54, 255))           # arms
    tl(t, 11, 11, 2, 3, (28, 36, 54, 255))
    tl(t, 5, 13, 2, 3, (26, 32, 48, 255))           # legs
    tl(t, 9, 13, 2, 3, (26, 32, 48, 255))
    tl(t, 4, 15, 3, 1, (220, 230, 240, 255))        # boots
    tl(t, 9, 15, 3, 1, (220, 230, 240, 255))
    tiles[8] = t

    # 9: light spark / coin
    t = tile_canvas()
    for (cx, cy, r, c) in [(8, 8, 7, (255, 170, 40, 120)), (8, 8, 5, (255, 210, 80, 230)), (8, 8, 3, (255, 248, 200, 255))]:
        ImageDraw.Draw(t).ellipse([cx - r, cy - r, cx + r, cy + r], fill=c)
    tl(t, 7, 2, 2, 12, (255, 235, 160, 140))
    tl(t, 2, 7, 12, 2, (255, 235, 160, 140))
    tiles[9] = t

    # 10: slime enemy
    t = tile_canvas()
    ImageDraw.Draw(t).ellipse([1, 5, 14, 15], fill=(150, 90, 220, 255))
    ImageDraw.Draw(t).ellipse([2, 6, 13, 11], fill=(190, 130, 250, 255))
    tl(t, 5, 9, 2, 3, (250, 250, 255, 255))
    tl(t, 9, 9, 2, 3, (250, 250, 255, 255))
    tl(t, 5, 10, 2, 1, (40, 20, 60, 255))
    tl(t, 9, 10, 2, 1, (40, 20, 60, 255))
    tl(t, 7, 13, 2, 1, (80, 40, 130, 255))
    tiles[10] = t

    # 11: lamp
    t = tile_canvas()
    tl(t, 7, 6, 2, 10, (70, 84, 100, 255))
    tl(t, 4, 3, 8, 4, (240, 210, 120, 255))
    tl(t, 5, 4, 6, 2, (255, 250, 220, 255))
    tl(t, 3, 2, 10, 1, (60, 72, 88, 255))
    ImageDraw.Draw(t).ellipse([1, 1, 14, 12], outline=(255, 220, 120, 110))
    tiles[11] = t

    # 12: vine / ladder
    t = tile_canvas()
    tl(t, 3, 0, 2, 16, (70, 160, 90, 255))
    tl(t, 11, 0, 2, 16, (70, 160, 90, 255))
    for y in range(1, 16, 5):
        tl(t, 3, y, 10, 2, (120, 210, 130, 255))
    tiles[12] = t

    for idx, img in tiles.items():
        gx, gy = idx % 8, idx // 8
        atlas.paste(img, (gx * 16, gy * 16))
    atlas.save(os.path.join(OUT, "atlas.png"))
    print("atlas.png", atlas.size)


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
    rnd = random.Random(20261225)
    for _ in range(140):
        x, y = rnd.randrange(W), rnd.randrange(0, 120)
        b = rnd.randrange(120, 255)
        dr.point((x, y), fill=(b, b, min(255, b + 20)))
    # aurora bands
    for band, col in [(0.30, (60, 220, 200, 34)), (0.45, (120, 90, 240, 30))]:
        pts = []
        for x in range(0, W + 1, 8):
            y = int(H * band + math.sin(x * 0.035 + band * 10) * 10 + math.sin(x * 0.011) * 14)
            pts.append((x, y))
        dr.line(pts, fill=col, width=10)
    # planet with ring
    pc = (238, 170, 96)
    dr.ellipse([218, 12, 296, 90], fill=pc + (235,))
    dr.ellipse([218, 12, 296, 52], fill=(255, 210, 150, 90))
    dr.ellipse([230, 62, 284, 82], fill=(200, 128, 70, 110))
    dr.arc([196, 30, 318, 104], 200, 340, fill=(255, 224, 160, 200), width=3)
    # distant skyline silhouettes
    rnd = random.Random(77)
    for layer, base, col, hmin, hmax in [(0, 128, (20, 26, 58, 255), 22, 66), (1, 146, (12, 16, 40, 255), 16, 50)]:
        x = 0
        while x < W:
            w = rnd.randrange(14, 30)
            h = rnd.randrange(hmin, hmax)
            dr.rectangle([x, base - h, x + w, H], fill=col)
            # windows
            for wy in range(base - h + 5, base - 2, 7):
                for wx in range(x + 3, x + w - 3, 6):
                    if rnd.random() < 0.35:
                        wc = (255, 214, 120, 230) if layer == 0 else (90, 220, 230, 230)
                        dr.rectangle([wx, wy, wx + 2, wy + 3], fill=wc)
            x += w + rnd.randrange(1, 4)
    # horizon ground strip
    dr.rectangle([0, 166, W, H], fill=(10, 14, 30, 255))
    img.save(os.path.join(OUT, "bg.png"))
    print("bg.png", img.size)


if __name__ == "__main__":
    make_atlas()
    make_bg()
