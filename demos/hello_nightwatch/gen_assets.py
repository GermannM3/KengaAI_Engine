# -*- coding: utf-8 -*-
"""Generate hello_nightwatch demo assets (reference: night-patrol ARPG look).

Outputs (deterministic, pure PIL + numpy):
  assets/street.png   1280x720 baked isometric rainy night intersection (wet asphalt,
                      headlight reflections, neon ad panels, buildings, cars, zebra)
  assets/fx.png       1024x1024 atlas, 4x4 grid of 256x256 cells:
                        0 glow, 1 electric aura ring, 2 rain streak, 3 spark,
                        4 ground splash ring, 5 vertical bolt, 6 hero idle,
                        7 hero cast, 8 ghoul walk A, 9 ghoul walk B, 10 ghoul lunge,
                        11 ghoul fallen, 12 red impact burst, 13 electric whip arc,
                        14 blade slash crescent, 15 blue cast flare
  assets/hud.png      1280x720 HUD overlay (portrait, orbs frame/gloss with holes,
                      skill bar, minimap, vignette)
  assets/hud_fill.png 256x128 orb fill: left 128x128 red HP liquid, right 128x128
                      blue mana liquid (drawn behind hud.png, clipped by level)
  assets/cast_white_lash.png / cast_chain_storm.png  280x44 cast bar frames
"""
import math, os, random
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "assets")
os.makedirs(OUT, exist_ok=True)
SS = 2
W, H = 1280, 720
FONT_DIR = r"C:\Windows\Fonts"


def font(name, size):
    for n in (name, "segoeui.ttf", "arial.ttf"):
        p = os.path.join(FONT_DIR, n)
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def new_layer(w=W, h=H):
    return Image.new("RGBA", (w * SS, h * SS), (0, 0, 0, 0))


def comp(base, lay, blur=0.0):
    if blur > 0:
        lay = lay.filter(ImageFilter.GaussianBlur(blur * SS))
    return Image.alpha_composite(base, lay)


def P(pts):
    return [(x * SS, y * SS) for x, y in pts]


def rgba(c, a):
    return (c[0], c[1], c[2], a)


def radial_cell(size, power, color, peak=255):
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    c = (size - 1) / 2.0
    r = np.sqrt((xx - c) ** 2 + (yy - c) ** 2) / c
    a = np.clip(1.0 - r, 0.0, 1.0) ** power
    out = np.zeros((size, size, 4), dtype=np.uint8)
    out[:, :, 0] = color[0]
    out[:, :, 1] = color[1]
    out[:, :, 2] = color[2]
    out[:, :, 3] = np.clip(a * peak, 0, 255).astype(np.uint8)
    return Image.fromarray(out, "RGBA")


# ===================================================================== street
def glow_ellipse(base, cx, cy, rx, ry, color, alpha, blur):
    lay = new_layer()
    d = ImageDraw.Draw(lay)
    d.ellipse([(cx - rx) * SS, (cy - ry) * SS, (cx + rx) * SS, (cy + ry) * SS], fill=rgba(color, alpha))
    return comp(base, lay, blur)


def glow_poly(base, pts, color, alpha, blur):
    lay = new_layer()
    d = ImageDraw.Draw(lay)
    d.polygon(P(pts), fill=rgba(color, alpha))
    return comp(base, lay, blur)


def glow_rect(base, x0, y0, x1, y1, color, alpha, blur):
    lay = new_layer()
    d = ImageDraw.Draw(lay)
    d.rectangle([x0 * SS, y0 * SS, x1 * SS, y1 * SS], fill=rgba(color, alpha))
    return comp(base, lay, blur)


def build_street():
    rnd = random.Random(20261227)
    img = Image.new("RGBA", (W * SS, H * SS), (38, 48, 58, 255))
    # --- broad tonal washes (blurred) ---
    img = glow_rect(img, 0, 0, W, 230, (52, 66, 80), 255, 36)          # far haze
    img = glow_rect(img, 0, 470, W, H, (12, 16, 21), 210, 44)          # near darkness
    img = glow_ellipse(img, 640, 340, 470, 170, (86, 106, 124), 92, 60)  # wet central sheen
    img = glow_ellipse(img, 330, 480, 300, 100, (74, 92, 108), 70, 46)
    img = glow_ellipse(img, 900, 250, 280, 80, (70, 88, 104), 60, 40)

    d = ImageDraw.Draw(img)

    # --- far sidewalk band + buildings ---
    # buildings band above the far sidewalk
    top_edge = [(0, 150), (470, 78), (1280, 30)]
    d.polygon(P(top_edge + [(1280, 0), (0, 0)]), fill=(40, 50, 60, 255))
    # building blocks
    blocks = [
        ([(0, 0), (356, 0), (356, 96), (0, 150)], (46, 56, 66)),
        ([(388, 0), (752, 0), (752, 52), (388, 98)], (38, 47, 56)),
        ([(786, 0), (1280, 0), (1280, 34), (786, 68)], (43, 53, 63)),
    ]
    for pts, col in blocks:
        d.polygon(P(pts), fill=rgba(col, 255))
    # facade floor bands / cornices
    for x0, x1, ys in [(0, 356, (34, 70, 108)), (388, 752, (30, 62, 96)), (786, 1280, (26, 54, 84))]:
        for i, yb in enumerate(ys):
            d.line(P([(x0, yb), (x1, yb - 14 + i * 3)]), fill=(24, 31, 39, 210), width=2 * SS)
    # windows: warm lit rectangles with glow
    win_glow = new_layer()
    dg = ImageDraw.Draw(win_glow)
    windows = []
    for i in range(11):
        wx = 18 + i * 30
        for wy in (26, 62, 96):
            if wy > 140 - wx * 0.18:
                continue
            windows.append((wx, wy - wx * 0.11, i, wy))
    for i in range(11):
        wx = 404 + i * 31
        for wy in (16, 44, 74):
            windows.append((wx, wy - (wx - 400) * 0.07, 100 + i, wy))
    for i in range(15):
        wx = 802 + i * 31
        for wy in (12, 36):
            windows.append((wx, wy - (wx - 800) * 0.06, 200 + i, wy))
    for (wx, wy, seed, row) in windows:
        lit = ((seed * 7 + row * 3) % 5) != 0
        col = (250, 214, 150) if lit else (30, 40, 50)
        a = 235 if lit else 255
        d.rectangle([wx * SS, wy * SS, (wx + 16) * SS, (wy + 22) * SS], fill=rgba(col, a))
        if lit:
            d.line(P([(wx + 8, wy), (wx + 8, wy + 22)]), fill=(120, 96, 64, 200), width=SS)
            dg.rectangle([(wx - 4) * SS, (wy - 4) * SS, (wx + 20) * SS, (wy + 26) * SS], fill=(255, 205, 130, 60))
    # door + shop signs
    d.rectangle([560 * SS, 22 * SS, 606 * SS, 80 * SS], fill=(26, 34, 42, 255))
    d.rectangle([566 * SS, 28 * SS, 600 * SS, 52 * SS], fill=(236, 196, 132, 180))
    img = comp(img, win_glow, 9)
    d = ImageDraw.Draw(img)

    # far sidewalk strip between buildings and road
    far_side = [(0, 150), (470, 78), (1280, 30), (1280, 116), (470, 150), (0, 200)]
    d.polygon(P(far_side), fill=(60, 72, 84, 255))
    # sidewalk tile joints
    for i in range(40):
        t = i / 39.0
        x0 = t * 1280
        ytop = 150 - t * 120 if x0 < 470 else 78 - (x0 - 470) * 0.059
        ybot = 200 - t * 84 if x0 < 470 else 150 - (x0 - 470) * 0.042
        d.line(P([(x0, ytop), (x0 - 10, ybot)]), fill=(48, 60, 72, 140), width=SS)
    # curb line of far sidewalk
    d.line(P([(0, 198), (470, 150), (1280, 114)]), fill=(110, 126, 140, 230), width=3 * SS)
    d.line(P([(0, 204), (470, 156), (1280, 120)]), fill=(18, 24, 30, 200), width=3 * SS)

    # --- right pedestrian island (curved curb) ---
    island = new_layer()
    di = ImageDraw.Draw(island)
    di.ellipse([1046 * SS, 232 * SS, 1400 * SS, 560 * SS], fill=(58, 70, 82, 255))
    di.ellipse([1040 * SS, 226 * SS, 1410 * SS, 566 * SS], outline=(118, 134, 148, 235), width=3 * SS)
    di.ellipse([1052 * SS, 238 * SS, 1400 * SS, 556 * SS], outline=(20, 26, 32, 170), width=2 * SS)
    img = Image.alpha_composite(img, island)
    d = ImageDraw.Draw(img)
    # island tile joints (arcs)
    for k in range(6):
        x = 1080 + k * 34
        d.line(P([(x, 250 + k * 4), (x - 26, 540)]), fill=(46, 58, 70, 130), width=SS)

    # --- bottom-left corner sidewalk ---
    bl = new_layer()
    db = ImageDraw.Draw(bl)
    db.ellipse([-220 * SS, 560 * SS, 300 * SS, 860 * SS], fill=(54, 66, 78, 255))
    db.ellipse([-228 * SS, 554 * SS, 306 * SS, 866 * SS], outline=(108, 124, 138, 230), width=3 * SS)
    img = Image.alpha_composite(img, bl)
    d = ImageDraw.Draw(img)

    # --- bottom-right foreground kerb ---
    d.polygon(P([(1000, 720), (1120, 640), (1280, 580), (1280, 720)]), fill=(46, 57, 68, 255))
    d.line(P([(1000, 720), (1120, 640), (1280, 580)]), fill=(104, 120, 134, 220), width=3 * SS)

    # --- road markings ---
    def dash_line(p0, p1, dash, gap, width, color):
        x0, y0 = p0
        x1, y1 = p1
        dx, dy = x1 - x0, y1 - y0
        ln = math.hypot(dx, dy)
        ux, uy = dx / ln, dy / ln
        nx, ny = -uy, ux
        pos = 0.0
        while pos < ln:
            e = min(pos + dash, ln)
            ax, ay = x0 + ux * pos, y0 + uy * pos
            bx, by = x0 + ux * e, y0 + uy * e
            hw = width * 0.5
            d.polygon(P([(ax + nx * hw, ay + ny * hw), (bx + nx * hw, by + ny * hw),
                         (bx - nx * hw, by - ny * hw), (ax - nx * hw, ay - ny * hw)]), fill=rgba(color, 150))
            pos += dash + gap

    dash_line((150, 600), (760, 380), 58, 34, 6, (186, 194, 202))
    dash_line((500, 172), (880, 596), 54, 32, 6, (186, 194, 202))
    dash_line((0, 470), (140, 430), 44, 30, 5, (170, 180, 190))
    # stop line
    d.polygon(P([(214, 250), (232, 246), (252, 292), (234, 297)]), fill=(196, 202, 208, 130))
    # lane arrow on the right (points left-up)
    ax, ay = 862, 478
    ux, uy = 0.93, -0.36
    nx, ny = 0.36, 0.93
    d.polygon(P([(ax + ux * 96 + nx * 9, ay + uy * 96 + ny * 9), (ax + ux * 96 - nx * 9, ay + uy * 96 - ny * 9),
                 (ax - nx * 9, ay - ny * 9), (ax - nx * 3, ay - ny * 3),
                 (ax - ux * 46, ay - uy * 46), (ax + nx * 3, ay + ny * 3), (ax + nx * 9, ay + ny * 9)]),
               fill=(196, 202, 208, 140))

    # --- zebra crossings ---
    zl = new_layer()
    dz = ImageDraw.Draw(zl)

    def zebra(cx, cy, step_x, step_y, n, w, h, skew):
        for i in range(n):
            x = cx + i * step_x
            y = cy + i * step_y
            dz.polygon(P([(x, y), (x + w, y - skew), (x + w + skew * 0.5, y + h - skew),
                          (x + skew * 0.5, y + h)]), fill=(204, 210, 214, 158))

    zebra(34, 318, 37, -6.6, 8, 25, 36, 8)        # left crossing
    zebra(252, 122, 34, -5.4, 8, 24, 32, -10)     # top-left crossing
    zebra(690, 146, 37, -5.2, 8, 24, 32, -8)      # top-right crossing
    zebra(1120, 280, 30, -9.0, 5, 20, 26, -16)    # right crossing (on island)
    img = comp(img, zl, 0.5)
    d = ImageDraw.Draw(img)

    # --- wet reflections / puddles (blurred layers) ---
    rl = new_layer()
    dr = ImageDraw.Draw(rl)
    # warm window reflections
    for (x, y, rx, ry) in [(90, 260, 90, 18), (300, 220, 70, 14), (470, 170, 60, 12), (900, 150, 80, 14)]:
        dr.ellipse([(x - rx) * SS, (y - ry) * SS, (x + rx) * SS, (y + ry) * SS], fill=(255, 200, 132, 46))
    # ad panel pink reflections
    dr.ellipse([420 * SS, 150 * SS, 540 * SS, 186 * SS], fill=(228, 120, 148, 66))
    dr.ellipse([1128 * SS, 286 * SS, 1250 * SS, 330 * SS], fill=(232, 134, 152, 70))
    # cool sky sheen streaks
    for (x, y, w, h) in [(520, 420, 240, 16), (250, 520, 200, 12), (700, 300, 160, 10), (860, 610, 180, 12)]:
        dr.ellipse([x * SS, y * SS, (x + w) * SS, (y + h) * SS], fill=(150, 176, 200, 34))
    img = comp(img, rl, 10)
    d = ImageDraw.Draw(img)

    # dark puddles
    pl = new_layer()
    dp = ImageDraw.Draw(pl)
    for (x, y, rx, ry) in [(300, 505, 120, 30), (660, 575, 95, 22), (880, 312, 74, 18), (170, 390, 60, 16), (760, 660, 110, 22)]:
        dp.ellipse([(x - rx) * SS, (y - ry) * SS, (x + rx) * SS, (y + ry) * SS], fill=(12, 18, 24, 150))
        dp.ellipse([(x - rx * 0.9) * SS, (y - ry * 0.8) * SS, (x + rx * 0.6) * SS, (y + ry * 0.2) * SS],
                   outline=(130, 156, 178, 70), width=2 * SS)
    img = comp(img, pl, 2.5)
    d = ImageDraw.Draw(img)
    # bright puddle rims
    for (x, y, rx, ry) in [(300, 505, 120, 30), (660, 575, 95, 22), (880, 312, 74, 18)]:
        d.arc([(x - rx) * SS, (y - ry) * SS, (x + rx) * SS, (y + ry) * SS], 195, 300, fill=(176, 200, 222, 110), width=2 * SS)

    # --- manholes ---
    for (cx, cy, rx, ry) in [(588, 434, 34, 15), (826, 560, 28, 12), (492, 332, 24, 10)]:
        d.ellipse([(cx - rx) * SS, (cy - ry) * SS, (cx + rx) * SS, (cy + ry) * SS], fill=(19, 25, 31, 255), outline=(78, 92, 104, 230), width=2 * SS)
        d.ellipse([(cx - rx + 5) * SS, (cy - ry + 3) * SS, (cx + rx - 5) * SS, (cy + ry - 3) * SS], outline=(44, 54, 64, 220), width=SS)

    # --- leaves / debris speckles ---
    for _ in range(150):
        if rnd.random() < 0.55:
            x = rnd.uniform(880, 1160)
            y = rnd.uniform(290, 400)
        elif rnd.random() < 0.6:
            x = rnd.uniform(90, 280)
            y = rnd.uniform(470, 580)
        else:
            x = rnd.uniform(420, 760)
            y = rnd.uniform(560, 700)
        r = rnd.uniform(1.4, 3.2)
        col = rnd.choice([(176, 146, 74), (150, 122, 60), (120, 100, 66), (198, 170, 96)])
        d.ellipse([(x - r * 2) * SS, (y - r) * SS, (x + r * 2) * SS, (y + r) * SS], fill=rgba(col, rnd.randint(120, 200)))

    # --- street lamps, ad panels, traffic lights, cars ---
    hl = new_layer()   # glow layer
    dh = ImageDraw.Draw(hl)

    def lamp_post(x, y_top, y_bot, side=1):
        d.line(P([(x, y_top), (x + 2, y_bot)]), fill=(18, 24, 30, 255), width=4 * SS)
        d.line(P([(x + 2, y_top + 6), (x + 18 * side, y_top)]), fill=(18, 24, 30, 255), width=3 * SS)
        hx, hy = x + 20 * side, y_top + 2
        d.ellipse([(hx - 6) * SS, (hy - 4) * SS, (hx + 6) * SS, (hy + 4) * SS], fill=(255, 236, 196, 255))
        dh.ellipse([(hx - 26) * SS, (hy - 22) * SS, (hx + 26) * SS, (hy + 22) * SS], fill=(255, 216, 156, 150))
        # cone
        dh.polygon(P([(hx - 8, hy), (hx + 8, hy), (hx + 90 * side + 40, y_bot + 110), (hx - 120 * side + 40, y_bot + 110)]),
                   fill=(255, 214, 156, 26))
        dh.ellipse([(hx - 120) * SS, (y_bot + 40) * SS, (hx + 150) * SS, (y_bot + 150) * SS], fill=(255, 214, 156, 34))

    lamp_post(40, 214, 330, 1)
    lamp_post(1188, 250, 350, -1)
    lamp_post(352, 96, 150, 0.1)
    lamp_post(1010, 92, 150, -0.3)

    def ad_panel(x0, y0, x1, y1, variant):
        d.rectangle([x0 * SS, y0 * SS, x1 * SS, y1 * SS], fill=(232, 222, 206, 255))
        w, h = x1 - x0, y1 - y0
        if variant == 0:
            d.ellipse([(x0 + w * 0.16) * SS, (y0 + h * 0.12) * SS, (x0 + w * 0.84) * SS, (y0 + h * 0.55) * SS], fill=(224, 96, 124, 255))
            d.rectangle([(x0 + w * 0.12) * SS, (y0 + h * 0.6) * SS, (x0 + w * 0.88) * SS, (y0 + h * 0.72) * SS], fill=(46, 60, 92, 255))
            d.rectangle([(x0 + w * 0.2) * SS, (y0 + h * 0.78) * SS, (x0 + w * 0.8) * SS, (y0 + h * 0.86) * SS], fill=(120, 120, 132, 255))
        else:
            d.ellipse([(x0 + w * 0.22) * SS, (y0 + h * 0.14) * SS, (x0 + w * 0.78) * SS, (y0 + h * 0.50) * SS], fill=(210, 70, 82, 255))
            d.polygon(P([(x0 + w * 0.2, y0 + h * 0.92), (x0 + w * 0.5, y0 + h * 0.48), (x0 + w * 0.8, y0 + h * 0.92)]), fill=(58, 76, 112, 255))
            d.rectangle([(x0 + w * 0.14) * SS, (y0 + h * 0.76) * SS, (x0 + w * 0.36) * SS, (y0 + h * 0.86) * SS], fill=(232, 196, 90, 255))
        dh.rectangle([(x0 - 8) * SS, (y0 - 8) * SS, (x1 + 8) * SS, (y1 + 8) * SS], fill=(255, 214, 196, 96))
        # reflection streak on wet ground
        dh.polygon(P([(x0 + 4, y1 + 8), (x1 + 6, y1 + 8), (x1 + 20, y1 + 110), (x0 + 24, y1 + 110)]), fill=(236, 150, 162, 46))

    # bus shelter A (top-left area)
    d.rectangle([404 * SS, 62 * SS, 520 * SS, 70 * SS], fill=(22, 28, 34, 255))
    d.rectangle([410 * SS, 70 * SS, 416 * SS, 132 * SS], fill=(22, 28, 34, 255))
    d.rectangle([508 * SS, 70 * SS, 514 * SS, 128 * SS], fill=(22, 28, 34, 255))
    d.rectangle([418 * SS, 74 * SS, 506 * SS, 128 * SS], fill=(52, 66, 80, 170))
    ad_panel(444, 78, 494, 124, 0)
    # bus shelter B (right side, larger)
    d.polygon(P([(1128, 150), (1262, 140), (1274, 152), (1140, 164)]), fill=(22, 29, 36, 255))
    d.rectangle([1136 * SS, 162 * SS, 1142 * SS, 252 * SS], fill=(20, 26, 32, 255))
    d.rectangle([1250 * SS, 152 * SS, 1256 * SS, 236 * SS], fill=(20, 26, 32, 255))
    d.rectangle([1142 * SS, 164 * SS, 1252 * SS, 232 * SS], fill=(50, 64, 78, 150))
    ad_panel(1162, 168, 1214, 226, 1)

    # traffic lights + signs
    def traffic_light(x, y, red=True):
        d.line(P([(x, y), (x, y + 74)]), fill=(18, 24, 30, 255), width=3 * SS)
        d.rectangle([(x - 9) * SS, (y - 24) * SS, (x + 9) * SS, (y + 4) * SS], fill=(20, 24, 28, 255))
        if red:
            d.ellipse([(x - 5) * SS, (y - 20) * SS, (x + 5) * SS, (y - 10) * SS], fill=(255, 76, 58, 255))
            dh.ellipse([(x - 20) * SS, (y - 26) * SS, (x + 20) * SS, (y + 14) * SS], fill=(255, 84, 60, 120))
        else:
            d.ellipse([(x - 5) * SS, (y - 8) * SS, (x + 5) * SS, (y + 2) * SS], fill=(80, 220, 130, 255))

    traffic_light(772, 84, True)
    # blue pedestrian-crossing signs
    for (sx, sy) in [(742, 6), (1240, 26)]:
        d.rectangle([sx * SS, sy * SS, (sx + 26) * SS, (sy + 26) * SS], fill=(40, 96, 182, 255), outline=(220, 226, 232, 255), width=2 * SS)
        d.polygon(P([(sx + 13, sy + 5), (sx + 22, sy + 21), (sx + 4, sy + 21)]), fill=(228, 234, 240, 255))
        d.line(P([(sx + 9, sy + 19), (sx + 13, sy + 13), (sx + 17, sy + 19)]), fill=(40, 96, 182, 255), width=2 * SS)

    img = comp(img, hl, 7)
    d = ImageDraw.Draw(img)
    # crisp lamp heads back on top of glow
    for (hx, hy) in [(60, 216), (1168, 252), (354, 98), (1004, 94)]:
        d.ellipse([(hx - 5) * SS, (hy - 3) * SS, (hx + 5) * SS, (hy + 3) * SS], fill=(255, 244, 214, 255))

    # --- cars ---
    def car(cx, cy, ang_deg, body, roof, lights=True, brake=False):
        a = math.radians(ang_deg)
        fx, fy = math.cos(a), math.sin(a)      # forward
        sx, sy = -fy, fx                        # side

        def pt(lx, ly):
            return (cx + fx * lx + sx * ly, cy + fy * lx + sy * ly)

        L, Wd = 92.0, 42.0
        # shadow
        d.polygon(P([pt(-L * 0.56, -Wd * 0.62), pt(L * 0.56, -Wd * 0.62), pt(L * 0.56, Wd * 0.62), pt(-L * 0.56, Wd * 0.62)]),
                  fill=(8, 12, 16, 180))
        # body
        d.polygon(P([pt(-L / 2, -Wd / 2), pt(L / 2, -Wd / 2), pt(L / 2, Wd / 2), pt(-L / 2, Wd / 2)]), fill=rgba(body, 255))
        # hood / trunk shading
        d.polygon(P([pt(L * 0.18, -Wd / 2), pt(L / 2, -Wd / 2 + 3), pt(L / 2, Wd / 2 - 3), pt(L * 0.18, Wd / 2)]), fill=rgba(tuple(min(255, c + 26) for c in body), 255))
        d.polygon(P([pt(-L / 2, -Wd / 2), pt(-L * 0.2, -Wd / 2), pt(-L * 0.2, Wd / 2), pt(-L / 2, Wd / 2)]), fill=rgba(tuple(int(c * 0.72) for c in body), 255))
        # cabin
        d.polygon(P([pt(-L * 0.22, -Wd * 0.42), pt(L * 0.12, -Wd * 0.42), pt(L * 0.2, -Wd * 0.28), pt(-L * 0.16, -Wd * 0.28)]),
                  fill=rgba(roof, 255))
        d.polygon(P([pt(-L * 0.22, Wd * 0.42), pt(L * 0.12, Wd * 0.42), pt(L * 0.2, Wd * 0.28), pt(-L * 0.16, Wd * 0.28)]),
                  fill=rgba(roof, 255))
        d.polygon(P([pt(-L * 0.16, -Wd * 0.28), pt(L * 0.2, -Wd * 0.28), pt(L * 0.14, Wd * 0.28), pt(-L * 0.16, Wd * 0.28)]),
                  fill=rgba(roof, 255))
        # windshield + rear glass
        d.polygon(P([pt(L * 0.12, -Wd * 0.4), pt(L * 0.21, -Wd * 0.3), pt(L * 0.21, Wd * 0.3), pt(L * 0.12, Wd * 0.4)]), fill=(22, 34, 48, 255))
        d.polygon(P([pt(-L * 0.22, -Wd * 0.4), pt(-L * 0.31, -Wd * 0.3), pt(-L * 0.31, Wd * 0.3), pt(-L * 0.22, Wd * 0.4)]), fill=(18, 28, 40, 255))
        # wheels
        for (wxp, wyp) in [(-L * 0.3, -Wd * 0.5), (-L * 0.3, Wd * 0.5), (L * 0.28, -Wd * 0.5), (L * 0.28, Wd * 0.5)]:
            px, py = pt(wxp, wyp)
            d.ellipse([(px - 6) * SS, (py - 6) * SS, (px + 6) * SS, (py + 6) * SS], fill=(10, 12, 16, 255))
        # lights
        for sgn in (-1, 1):
            hx, hy = pt(L / 2, sgn * Wd * 0.34)
            tx, ty = pt(-L / 2, sgn * Wd * 0.36)
            if lights:
                d.ellipse([(hx - 5) * SS, (hy - 4) * SS, (hx + 5) * SS, (hy + 4) * SS], fill=(240, 248, 255, 255))
                # glare + long wet reflection streak ahead of the car
                dh.ellipse([(hx - 24) * SS, (hy - 18) * SS, (hx + 24) * SS, (hy + 18) * SS], fill=(210, 232, 255, 170))
                p1 = pt(L / 2 + 6, sgn * Wd * 0.34 - 9)
                p2 = pt(L / 2 + 6, sgn * Wd * 0.34 + 9)
                p3 = pt(L / 2 + 175, sgn * Wd * 0.34 + 30 * sgn + 14)
                p4 = pt(L / 2 + 175, sgn * Wd * 0.34 + 30 * sgn - 14)
                dh.polygon(P([p1, p2, p3, p4]), fill=(214, 234, 255, 96))
                c1 = pt(L / 2 + 10, sgn * Wd * 0.34 - 4)
                c2 = pt(L / 2 + 10, sgn * Wd * 0.34 + 4)
                c3 = pt(L / 2 + 120, sgn * Wd * 0.34 + 14 * sgn + 5)
                c4 = pt(L / 2 + 120, sgn * Wd * 0.34 + 14 * sgn - 5)
                dh.polygon(P([c1, c2, c3, c4]), fill=(240, 248, 255, 110))
            if brake:
                d.ellipse([(tx - 4) * SS, (ty - 3) * SS, (tx + 4) * SS, (ty + 3) * SS], fill=(255, 62, 48, 255))
                dh.ellipse([(tx - 16) * SS, (ty - 10) * SS, (tx + 16) * SS, (ty + 10) * SS], fill=(255, 70, 50, 120))

    car(86, 196, 18, (44, 92, 168), (30, 62, 116), lights=True, brake=False)     # blue car left
    car(240, 58, 6, (146, 112, 46), (96, 74, 32), lights=False, brake=True)      # gold car top-left (tail lights)
    car(892, 104, 196, (118, 116, 58), (78, 78, 40), lights=True, brake=False)   # olive car top-right
    car(1084, 512, 188, (196, 166, 62), (128, 108, 42), lights=True, brake=False)  # yellow taxi bottom-right

    img = comp(img, hl, 8)
    d = ImageDraw.Draw(img)
    # crisp headlight cores on top
    for (hx, hy) in [(86 + 50, 196 + 14), (78, 216), (886 - 48, 104 + 6), (1036, 524)]:
        d.ellipse([(hx - 4) * SS, (hy - 3) * SS, (hx + 4) * SS, (hy + 3) * SS], fill=(246, 250, 255, 255))
    # red glow of tail lights
    tl = new_layer()
    dt = ImageDraw.Draw(tl)
    dt.ellipse([190 * SS, 42 * SS, 232 * SS, 74 * SS], fill=(255, 70, 50, 110))
    img = comp(img, tl, 6)
    d = ImageDraw.Draw(img)

    # --- final grading: cool mist top, vignette, grain ---
    img = glow_rect(img, 0, 0, W, 70, (66, 88, 108), 90, 30)
    vig = new_layer()
    dv = ImageDraw.Draw(vig)
    dv.rectangle([0, 0, W * SS, H * SS], fill=(6, 10, 16, 86))
    hole = Image.new("L", (W * SS, H * SS), 255)
    dh2 = ImageDraw.Draw(hole)
    dh2.ellipse([-200 * SS, -160 * SS, (W + 200) * SS, (H + 170) * SS], fill=0)
    hole = hole.filter(ImageFilter.GaussianBlur(90 * SS))
    vig.putalpha(Image.composite(vig.getchannel("A"), Image.new("L", vig.size, 40), hole.point(lambda v: 255 - v)))
    img = Image.alpha_composite(img, vig)

    out = img.resize((W, H), Image.LANCZOS).convert("RGB")
    arr = np.asarray(out).astype(np.float32)
    rng = np.random.default_rng(20261227)
    grain = rng.normal(0, 3.6, (H, W, 1))
    arr = np.clip(arr + grain, 0, 255).astype(np.uint8)
    Image.fromarray(arr, "RGB").save(os.path.join(OUT, "street.png"))
    print("street.png", os.path.getsize(os.path.join(OUT, "street.png")))


# ===================================================================== fx atlas
CELL = 256


class Cell:
    """A 256x256 cell drawn at 2x (512x512), composited into the 2048 atlas."""

    def __init__(self, rnd=None):
        self.img = Image.new("RGBA", (CELL * SS, CELL * SS), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.img)
        self.rnd = rnd or random.Random(1)

    @staticmethod
    def _p(pts):
        return [(x * SS, y * SS) for x, y in pts]

    def poly(self, pts, fill):
        self.d.polygon(self._p(pts), fill=fill)

    def ell(self, cx, cy, rx, ry, fill=None, outline=None, width=1.0):
        self.d.ellipse([(cx - rx) * SS, (cy - ry) * SS, (cx + rx) * SS, (cy + ry) * SS], fill=fill, outline=outline, width=max(1, int(round(width * SS))))

    def line(self, pts, fill, width=2.0):
        self.d.line(self._p(pts), fill=fill, width=max(1, int(round(width * SS))), joint="curve")

    def glow(self, fn, blur):
        lay = Image.new("RGBA", self.img.size, (0, 0, 0, 0))
        fn(lay)
        lay = lay.filter(ImageFilter.GaussianBlur(blur * SS))
        self.img = Image.alpha_composite(lay, self.img)
        self.d = ImageDraw.Draw(self.img)

    def paste(self, other, ox, oy):
        self.img.alpha_composite(other.img, (ox, oy))


def cell_glow(rnd):
    return radial_cell(CELL * SS, 2.2, (255, 255, 255)).resize((CELL, CELL), Image.LANCZOS)


def cell_aura_ring(rnd):
    c = Cell(rnd)
    # soft blue aura fill
    c.ell(128, 164, 104, 46, fill=(70, 140, 235, 30))
    c.ell(128, 164, 74, 32, fill=(120, 180, 255, 26))

    def outer(lay):
        dl = ImageDraw.Draw(lay)
        pts = []
        for i in range(49):
            a = i / 48.0 * math.tau
            r = 1.0 + 0.06 * math.sin(i * 2.7) + 0.04 * c.rnd.uniform(-1, 1)
            pts.append(((128 + math.cos(a) * 100 * r) * SS, (166 + math.sin(a) * 44 * r) * SS))
        dl.line(pts, fill=(90, 160, 255, 200), width=9 * SS, joint="curve")

    c.glow(outer, 7)
    pts = []
    for i in range(49):
        a = i / 48.0 * math.tau
        r = 1.0 + 0.08 * math.sin(i * 3.1 + 1.0) + 0.05 * c.rnd.uniform(-1, 1)
        pts.append((128 + math.cos(a) * 98 * r, 166 + math.sin(a) * 43 * r))
    c.line(pts, (226, 242, 255, 235), 3.4)
    pts2 = []
    for i in range(41):
        a = i / 40.0 * math.tau
        r = 0.86 + 0.07 * math.sin(i * 4.3)
        pts2.append((128 + math.cos(a) * 78 * r, 162 + math.sin(a) * 34 * r))
    c.line(pts2, (170, 214, 255, 170), 2.2)
    # little sparks on the ring
    for _ in range(10):
        a = c.rnd.uniform(0, math.tau)
        x, y = 128 + math.cos(a) * 99, 166 + math.sin(a) * 44
        c.ell(x, y, 2.2, 2.2, fill=(240, 250, 255, 230))
    return c.img


def cell_rain(rnd):
    c = Cell(rnd)
    for i in range(10):
        t = i / 9.0
        x = 170 - 62 * t
        y = 14 + 228 * t
        a = int(30 + 200 * t)
        c.line([(x, y), (x - 62 / 9.0, y + 228 / 9.0)], (198, 220, 245, a), 2.6)
    return c.img


def cell_spark(rnd):
    c = Cell(rnd)

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.ellipse([(128 - 40) * SS, (128 - 40) * SS, (128 + 40) * SS, (128 + 40) * SS], fill=(255, 240, 210, 170))

    c.glow(g, 16)
    for ang, ln in [(0, 86), (90, 86), (45, 40), (135, 40)]:
        a = math.radians(ang)
        dx, dy = math.cos(a), math.sin(a)
        w = 7 if ln > 50 else 4
        c.poly([(128 + dx * ln, 128 + dy * ln), (128 - dy * w, 128 + dx * w), (128 - dx * ln * 0.35, 128 - dy * ln * 0.35),
                (128 + dy * w, 128 - dx * w)], fill=(255, 252, 238, 245))
    c.ell(128, 128, 10, 10, fill=(255, 255, 250, 255))
    return c.img


def cell_splash(rnd):
    c = Cell(rnd)

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.ellipse([(128 - 62) * SS, (128 - 22) * SS, (128 + 62) * SS, (128 + 22) * SS], outline=(190, 220, 250, 150), width=8 * SS)

    c.glow(g, 6)
    c.ell(128, 128, 58, 19, outline=(226, 240, 255, 210), width=3.0)
    c.ell(128, 128, 30, 9, outline=(200, 226, 252, 130), width=1.6)
    return c.img


def cell_bolt(rnd):
    c = Cell(rnd)
    pts = [(128, 8)]
    y = 8
    x = 128
    while y < 246:
        y += rnd.uniform(20, 30)
        x = 128 + rnd.uniform(-24, 24)
        pts.append((x, min(y, 248)))

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.line([(px * SS, py * SS) for px, py in pts], fill=(90, 160, 255, 230), width=16 * SS, joint="curve")

    c.glow(g, 6)
    c.line(pts, (244, 250, 255, 255), 5.0)
    for (px, py) in pts[1:-1:2]:
        c.ell(px, py, 3, 3, fill=(255, 255, 255, 250))
    return c.img


def _ground_shadow(c, cx, cy, rx, ry, a=120):
    lay = Image.new("RGBA", c.img.size, (0, 0, 0, 0))
    dl = ImageDraw.Draw(lay)
    dl.ellipse([(cx - rx) * SS, (cy - ry) * SS, (cx + rx) * SS, (cy + ry) * SS], fill=(6, 10, 14, a))
    lay = lay.filter(ImageFilter.GaussianBlur(5 * SS))
    c.img = Image.alpha_composite(lay, c.img)
    c.d = ImageDraw.Draw(c.img)


def cell_hero(rnd, cast=False):
    c = Cell(rnd)
    _ground_shadow(c, 128, 236, 52, 11, 135)
    coat_dark = (26, 31, 40, 255)
    coat_mid = (40, 48, 60, 255)
    coat_hi = (66, 80, 98, 255)
    rim = (120, 186, 255, 220)
    skin = (176, 142, 118, 255)
    hair = (30, 26, 24, 255)
    # coat tails (long coat flaring down)
    c.poly([(96, 132), (160, 132), (176, 224), (150, 232), (128, 214), (104, 232), (80, 222)], coat_dark)
    c.poly([(104, 136), (126, 136), (118, 222), (92, 222)], coat_mid)
    c.poly([(134, 138), (156, 138), (166, 220), (144, 226)], (34, 40, 52, 255))
    # boots
    c.poly([(104, 214), (124, 214), (124, 234), (98, 236), (96, 228)], (16, 18, 24, 255))
    c.poly([(134, 214), (154, 214), (160, 230), (158, 236), (132, 234)], (16, 18, 24, 255))
    # torso
    c.poly([(94, 86), (162, 86), (166, 108), (154, 140), (102, 140), (90, 108)], coat_mid)
    c.poly([(110, 90), (128, 90), (124, 138), (106, 138)], coat_hi)
    # belt
    c.poly([(100, 132), (156, 132), (156, 140), (100, 140)], (18, 20, 26, 255))
    c.ell(128, 136, 5, 5, fill=(150, 118, 66, 255))
    # shoulders / pauldrons
    c.poly([(80, 88), (100, 78), (112, 90), (92, 104)], (52, 62, 78, 255))
    c.poly([(156, 78), (176, 88), (164, 104), (144, 90)], (52, 62, 78, 255))
    # arms
    if not cast:
        c.poly([(78, 98), (92, 96), (96, 148), (84, 160), (74, 148)], coat_mid)
        c.poly([(164, 96), (178, 98), (182, 148), (172, 160), (160, 148)], coat_mid)
        hand_r = (170, 152, 76)
    else:
        c.poly([(78, 98), (92, 96), (96, 148), (84, 160), (74, 148)], coat_mid)
        # right arm raised, crackling with lightning
        c.poly([(160, 98), (176, 90), (204, 62), (214, 72), (186, 102), (170, 116)], coat_mid)
        hand_r = (206, 66)
    # head + neck
    c.poly([(120, 74), (136, 74), (138, 88), (118, 88)], (150, 120, 100, 255))
    c.ell(128, 62, 15, 18, fill=skin)
    c.poly([(112, 58), (116, 44), (132, 40), (146, 48), (146, 60), (138, 52), (122, 52), (114, 64)], hair)
    c.poly([(119, 66), (137, 66), (136, 80), (121, 80)], (36, 26, 22, 255))  # stubble
    # blue rim light on the left contour (aura bounce)
    c.line([(94, 90), (86, 146), (82, 220)], rim, 2.6)
    c.line([(104, 148), (126, 136)], (110, 170, 240, 140), 2.0)
    if cast:
        lay = Image.new("RGBA", c.img.size, (0, 0, 0, 0))
        dl = ImageDraw.Draw(lay)
        dl.ellipse([(hand_r[0] - 34) * SS, (hand_r[1] - 34) * SS, (hand_r[0] + 34) * SS, (hand_r[1] + 34) * SS], fill=(120, 186, 255, 190))
        dl.ellipse([(60 - 20) * SS, (200 - 20) * SS, (60 + 20) * SS, (200 + 20) * SS], fill=(90, 160, 255, 100))
        lay = lay.filter(ImageFilter.GaussianBlur(11 * SS))
        c.img = Image.alpha_composite(lay, c.img)
        c.d = ImageDraw.Draw(c.img)
        c.ell(hand_r[0], hand_r[1], 7, 7, fill=(244, 250, 255, 255))
        c.line([(206, 66), (222, 40), (204, 28), (228, 8)], (236, 246, 255, 235), 2.6)
        c.line([(206, 66), (188, 40), (202, 24)], (190, 224, 255, 200), 2.0)
        c.line([(74, 148), (58, 120), (72, 102)], (200, 228, 255, 210), 2.2)
    return c.img


def cell_ghoul(rnd, kind):
    c = Cell(rnd)
    body = (118, 124, 130, 255)
    dark = (74, 80, 88, 255)
    hi = (158, 164, 170, 255)
    if kind == "dead":
        _ground_shadow(c, 128, 232, 74, 16, 120)
        c.ell(126, 222, 78, 20, fill=(52, 20, 24, 190))  # blood pool
        c.poly([(72, 208), (104, 184), (150, 190), (188, 212), (182, 228), (128, 232), (80, 226)], dark)
        c.poly([(96, 196), (140, 186), (170, 204), (120, 212)], (92, 96, 104, 255))
        c.ell(84, 214, 18, 13, fill=body)
        c.ell(80, 212, 2.2, 2.2, fill=(120, 40, 40, 200))
        c.ell(92, 214, 2.2, 2.2, fill=(120, 40, 40, 200))
        return c.img

    _ground_shadow(c, 128, 236, 56, 12, 130)
    if kind == "lunge":
        # horizontal lunging creature, claws to the right
        c.poly([(64, 172), (84, 130), (132, 116), (170, 132), (190, 158), (150, 176), (104, 186)], body)
        c.poly([(84, 130), (116, 116), (140, 126), (112, 146), (82, 150)], hi)
        c.poly([(104, 186), (132, 174), (150, 182), (138, 214), (120, 234), (104, 232), (112, 206)], dark)
        c.poly([(150, 150), (196, 138), (236, 146), (238, 154), (200, 156), (162, 168)], body)
        c.line([(232, 146), (246, 138)], (206, 212, 220, 255), 3)
        c.line([(234, 152), (250, 156)], (206, 212, 220, 255), 3)
        c.ell(64, 176, 22, 20, fill=body)
        c.poly([(52, 160), (60, 148), (70, 158)], dark)
        c.ell(48, 212, 14, 9, fill=dark)
        c.ell(84, 216, 14, 9, fill=dark)
        glow_eyes = [(56, 176), (70, 180)]
    else:
        step = 1 if kind == "a" else -1
        # hunched torso
        c.poly([(86, 198), (78, 138), (96, 104), (136, 92), (170, 108), (178, 146), (162, 190), (140, 204), (108, 204)], body)
        c.poly([(96, 104), (136, 92), (160, 104), (140, 122), (108, 126), (86, 138)], hi)
        c.poly([(100, 126), (128, 136), (116, 190), (94, 196), (86, 150)], dark)
        # head low in front (to the left)
        c.ell(92, 108, 22, 20, fill=body)
        c.poly([(72, 98), (82, 84), (90, 98)], dark)
        c.poly([(96, 88), (106, 80), (108, 96)], dark)
        c.poly([(72, 112), (86, 118), (84, 128), (72, 122)], dark)
        # long arms with claws
        sw = 8 * step
        c.poly([(160, 118), (184, 150 + sw), (200, 196 + sw), (192, 210 + sw), (176, 204 + sw), (172, 164 + sw), (150, 134)], body)
        c.line([(198, 198 + sw), (210, 214 + sw)], (200, 206, 214, 255), 3)
        c.line([(190, 210 + sw), (200, 228 + sw)], (200, 206, 214, 255), 3)
        c.poly([(84, 130), (100, 140), (96, 180), (84, 196), (74, 170)], dark)
        c.line([(74, 170), (66, 190), (72, 202)], (186, 194, 204, 255), 3)
        # legs
        if step > 0:
            c.poly([(106, 198), (130, 200), (124, 236), (104, 236)], dark)
            c.poly([(138, 198), (158, 192), (168, 226), (154, 236)], body)
        else:
            c.poly([(100, 196), (122, 200), (110, 226), (94, 236), (90, 222)], body)
            c.poly([(140, 200), (162, 194), (160, 232), (140, 236)], dark)
        glow_eyes = [(86, 108), (99, 110)]
    # red eyes
    for (ex, ey) in glow_eyes:
        c.ell(ex, ey, 5, 5, fill=(255, 70, 50, 110))
        c.ell(ex, ey, 2.6, 2.6, fill=(255, 120, 90, 255))
    return c.img


def cell_burst(rnd):
    c = Cell(rnd)
    cx, cy = 128, 128

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.ellipse([(cx - 90) * SS, (cy - 90) * SS, (cx + 90) * SS, (cy + 90) * SS], fill=(255, 92, 58, 130))

    c.glow(g, 16)
    n = 14
    for i in range(n):
        a = i / n * math.tau + 0.2
        r_out = 112 if i % 2 == 0 else 74
        r_in = 16
        w = 0.10 if i % 2 == 0 else 0.07
        p1 = (cx + math.cos(a) * r_out, cy + math.sin(a) * r_out)
        p2 = (cx + math.cos(a + w) * r_in, cy + math.sin(a + w) * r_in)
        p3 = (cx + math.cos(a) * r_in * 0.4, cy + math.sin(a) * r_in * 0.4)
        p4 = (cx + math.cos(a - w) * r_in, cy + math.sin(a - w) * r_in)
        c.poly([p1, p2, p3, p4], (255, 132 + (i % 3) * 24, 70, 235))
    c.ell(cx, cy, 20, 20, fill=(255, 232, 190, 245))
    return c.img


def cell_whip_arc(rnd):
    c = Cell(rnd)
    pts = []
    for i in range(33):
        t = i / 32.0
        a = math.radians(-165 + t * 150)
        r = 118 + 12 * math.sin(i * 2.3) + rnd.uniform(-7, 7)
        pts.append((128 + math.cos(a) * r, 150 + math.sin(a) * r * 0.62))

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.line([(x * SS, y * SS) for x, y in pts], fill=(96, 168, 255, 210), width=15 * SS, joint="curve")

    c.glow(g, 7)
    c.line(pts, (238, 247, 255, 250), 5.0)
    for i in range(1, len(pts) - 1, 3):
        x, y = pts[i]
        c.line([(x, y), (x + rnd.uniform(-18, 18), y + rnd.uniform(-20, 20))], (190, 226, 255, 190), 1.8)
    return c.img


def cell_slash(rnd):
    c = Cell(rnd)
    pts = []
    for i in range(25):
        t = i / 24.0
        a = math.radians(-150 + t * 140)
        r = 116
        pts.append((118 + math.cos(a) * r, 150 + math.sin(a) * r * 0.75))

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.line([(x * SS, y * SS) for x, y in pts], fill=(170, 214, 255, 170), width=16 * SS, joint="curve")

    c.glow(g, 6)
    c.line(pts[2:-2], (244, 250, 255, 245), 5.0)
    inner = [(118 + math.cos(math.radians(-150 + i / 24.0 * 140)) * 96, 150 + math.sin(math.radians(-150 + i / 24.0 * 140)) * 96 * 0.75) for i in range(25)]
    c.line(inner[4:-4], (150, 196, 255, 120), 2.0)
    return c.img


def cell_flare(rnd):
    c = Cell(rnd)

    def g(lay):
        dl = ImageDraw.Draw(lay)
        dl.ellipse([(128 - 70) * SS, (128 - 70) * SS, (128 + 70) * SS, (128 + 70) * SS], fill=(120, 186, 255, 200))

    c.glow(g, 20)
    for i in range(16):
        a = i / 16.0 * math.tau
        r_out = 122 if i % 2 == 0 else 72
        dx, dy = math.cos(a), math.sin(a)
        c.line([(128 + dx * 12, 128 + dy * 12), (128 + dx * r_out, 128 + dy * r_out)], (226, 242, 255, 220), 3.0)
    c.ell(128, 128, 18, 18, fill=(246, 251, 255, 255))
    return c.img


def build_fx():
    rnd = random.Random(4242)
    atlas = Image.new("RGBA", (CELL * 4 * SS, CELL * 4 * SS), (0, 0, 0, 0))
    cells = [cell_glow(rnd), cell_aura_ring(rnd), cell_rain(rnd), cell_spark(rnd),
             cell_splash(rnd), cell_bolt(rnd), cell_hero(rnd, False), cell_hero(rnd, True),
             cell_ghoul(rnd, "a"), cell_ghoul(rnd, "b"), cell_ghoul(rnd, "lunge"), cell_ghoul(rnd, "dead"),
             cell_burst(rnd), cell_whip_arc(rnd), cell_slash(rnd), cell_flare(rnd)]
    for i, img in enumerate(cells):
        if isinstance(img, Image.Image) and img.size == (CELL * SS, CELL * SS):
            tile = img
        else:
            tile = img.resize((CELL * SS, CELL * SS), Image.LANCZOS)
        col, row = i % 4, i // 4
        atlas.alpha_composite(tile, (col * CELL * SS, row * CELL * SS))
    out = atlas.resize((CELL * 4, CELL * 4), Image.LANCZOS)
    out.save(os.path.join(OUT, "fx.png"))
    print("fx.png", os.path.getsize(os.path.join(OUT, "fx.png")))


# ===================================================================== HUD
def build_hud():
    SS2 = 2
    img = Image.new("RGBA", (W * SS2, H * SS2), (0, 0, 0, 0*255))
    d = ImageDraw.Draw(img)

    def R(x0, y0, x1, y1):
        return [x0 * SS2, y0 * SS2, x1 * SS2, y1 * SS2]

    # ---- vignette (subtle dark corners) ----
    vig = Image.new("RGBA", (W * SS2, H * SS2), (4, 7, 12, 0))
    va = Image.new("L", (W * SS2, H * SS2), 0)
    dv = ImageDraw.Draw(va)
    dv.rectangle(R(0, 0, W, H), fill=120)
    hole = Image.new("L", (W * SS2, H * SS2), 255)
    dh = ImageDraw.Draw(hole)
    dh.ellipse([-260 * SS2, -220 * SS2, (W + 260) * SS2, (H + 230) * SS2], fill=0)
    hole = hole.filter(ImageFilter.GaussianBlur(90 * SS2))
    va = Image.composite(va, Image.new("L", va.size, 0), Image.eval(hole, lambda v: 255 - v))
    vig.putalpha(va)
    img = Image.alpha_composite(img, vig)
    d = ImageDraw.Draw(img)

    gold = (156, 126, 76, 255)
    gold_d = (86, 68, 42, 255)
    bronze = (58, 48, 36, 255)
    bronze_hi = (128, 104, 68, 255)

    def orb(cx, cy, kind):
        rr = 62
        # outer bronze ring
        d.ellipse(R(cx - rr - 10, cy - rr - 10, cx + rr + 10, cy + rr + 10), fill=bronze)
        d.ellipse(R(cx - rr - 10, cy - rr - 10, cx + rr + 10, cy + rr + 10), outline=gold, width=3 * SS2)
        d.ellipse(R(cx - rr - 5, cy - rr - 5, cx + rr + 5, cy + rr + 5), outline=gold_d, width=2 * SS2)
        # inner thin rim, then punch a transparent hole for the liquid
        d.ellipse(R(cx - rr, cy - rr, cx + rr, cy + rr), fill=bronze)
        hole_l = Image.new("L", (256 * SS2, 256 * SS2), 255)
        dh2 = ImageDraw.Draw(hole_l)
        dh2.ellipse([(128 - rr + 3) * SS2, (128 - rr + 3) * SS2, (128 + rr - 3) * SS2, (128 + rr - 3) * SS2], fill=0)
        hole_l = hole_l.filter(ImageFilter.GaussianBlur(SS2))
        region = img.crop((int((cx - 128) * SS2), int((cy - 128) * SS2), int((cx + 128) * SS2), int((cy + 128) * SS2)))
        ra = region.getchannel("A").point(lambda v: 0)
        ra = Image.composite(region.getchannel("A"), ra, hole_l)
        region.putalpha(ra)
        img.paste(region, (int((cx - 128) * SS2), int((cy - 128) * SS2)))
        # glass gloss highlight arc (top-left) drawn over the hole
        gx0, gy0 = cx - rr + 10, cy - rr + 10
        d.arc(R(gx0, gy0, gx0 + rr * 1.1, gy0 + rr * 1.0), 185, 265, fill=(255, 255, 255, 96), width=5 * SS2)
        d.arc(R(cx - rr + 8, cy - rr + 8, cx + rr - 8, cy + rr - 8), 300, 350, fill=(255, 255, 255, 40), width=3 * SS2)
        # decorative claw / gargoyle silhouette on the far side
        side = -1 if kind == "hp" else 1
        bx = cx + side * 78
        d.polygon([((bx) * SS2, (cy - 34) * SS2), ((bx + side * 18) * SS2, (cy - 52) * SS2), ((bx + side * 10) * SS2, (cy - 18) * SS2),
                   ((bx + side * 30) * SS2, (cy + 4) * SS2), ((bx + side * 8) * SS2, (cy + 4) * SS2), ((bx - side * 6) * SS2, (cy + 36) * SS2),
                   ((bx - side * 14) * SS2, (cy + 6) * SS2)], fill=bronze)
        d.line([((bx + side * 10) * SS2, (cy - 40) * SS2), ((bx + side * 20) * SS2, (cy - 6) * SS2)], fill=bronze_hi, width=2 * SS2)

    orb(342, 664, "hp")
    orb(926, 664, "mana")

    # ---- portrait top-left ----
    d.rectangle(R(14, 14, 72, 76), fill=(22, 22, 24, 235), outline=gold, width=2 * SS2)
    d.rectangle(R(18, 18, 68, 72), fill=(46, 54, 64, 255))
    # hooded head
    d.polygon([(24 * SS2, 72 * SS2), (30 * SS2, 46 * SS2), (42 * SS2, 34 * SS2), (58 * SS2, 38 * SS2), (64 * SS2, 56 * SS2), (64 * SS2, 72 * SS2)], fill=(30, 34, 42, 255))
    d.ellipse(R(36, 36, 56, 60), fill=(176, 142, 118, 255))
    d.polygon([(34 * SS2, 44 * SS2), (40 * SS2, 30 * SS2), (56 * SS2, 30 * SS2), (60 * SS2, 44 * SS2), (52 * SS2, 40 * SS2), (42 * SS2, 40 * SS2)], fill=(28, 24, 22, 255))
    d.rectangle(R(40, 62, 54, 72), fill=(140, 112, 92, 255))
    d.line(P2([(20, 58), (28, 40)], SS2), fill=(120, 186, 255, 150), width=2 * SS2)
    # hp strip under portrait
    d.rectangle(R(14, 80, 72, 87), fill=(16, 20, 24, 230), outline=(70, 58, 38, 255), width=SS2)
    d.rectangle(R(16, 82, 70, 85), fill=(92, 196, 96, 255))
    f_name = font("segoeui.ttf", 11 * SS2)
    d.text((16 * SS2, 90 * SS2), "Raven", font=f_name, fill=(232, 224, 206, 235))

    # ---- skill bar (6 slots) ----
    slot_w, slot_h, gap = 46, 46, 4
    x0 = 640 - (6 * slot_w + 5 * gap) // 2 + 12
    y0 = 642
    keys = ["Q", "W", "E", "R", "1", "2"]
    icons = ["blade", "light", "vortex", "frost", "sword", "ember"]
    f_key = font("segoeui.ttf", 10 * SS2)
    for i in range(6):
        sx = x0 + i * (slot_w + gap)
        d.rectangle(R(sx - 3, y0 - 3, sx + slot_w + 3, y0 + slot_h + 3), fill=bronze, outline=gold, width=2 * SS2)
        d.rectangle(R(sx, y0, sx + slot_w, y0 + slot_h), fill=(18, 20, 26, 235))
        cx, cy = sx + slot_w // 2, y0 + slot_h // 2
        ic = icons[i]
        if ic == "blade":
            d.polygon([((cx - 14) * SS2, (cy + 14) * SS2), ((cx + 12) * SS2, (cy - 14) * SS2), ((cx + 16) * SS2, (cy - 10) * SS2), ((cx - 8) * SS2, (cy + 16) * SS2)], fill=(238, 206, 120, 255))
            d.line(P2([(cx - 14, cy + 14), (cx - 18, cy + 18)], SS2), fill=(150, 110, 60, 255), width=4 * SS2)
        elif ic == "light":
            d.ellipse(R(cx - 16, cy - 16, cx + 16, cy + 16), fill=(120, 82, 196, 190))
            d.line(P2([(cx + 4, cy - 15), (cx - 5, cy - 1), (cx + 3, cy + 1), (cx - 5, cy + 15)], SS2), fill=(240, 232, 255, 255), width=3 * SS2)
        elif ic == "vortex":
            d.ellipse(R(cx - 15, cy - 15, cx + 15, cy + 15), outline=(150, 108, 226, 255), width=4 * SS2)
            d.ellipse(R(cx - 6, cy - 6, cx + 6, cy + 6), fill=(196, 160, 250, 255))
        elif ic == "frost":
            for k in range(4):
                a = k * math.pi / 4
                dx, dy = math.cos(a) * 15, math.sin(a) * 15
                d.line(P2([(cx - dx, cy - dy), (cx + dx, cy + dy)], SS2), fill=(140, 220, 250, 255), width=2 * SS2)
            d.ellipse(R(cx - 4, cy - 4, cx + 4, cy + 4), fill=(220, 244, 255, 255))
        elif ic == "sword":
            d.polygon([((cx - 16) * SS2, (cy + 12) * SS2), ((cx + 10) * SS2, (cy - 15) * SS2), ((cx + 15) * SS2, (cy - 10) * SS2), ((cx - 10) * SS2, (cy + 16) * SS2)], fill=(236, 188, 112, 255))
            d.line(P2([(cx - 4, cy - 4), (cx + 4, cy + 4)], SS2), fill=(255, 240, 200, 200), width=2 * SS2)
        else:
            d.ellipse(R(cx - 14, cy - 14, cx + 14, cy + 14), fill=(204, 96, 44, 200))
            d.ellipse(R(cx - 6, cy - 4, cx + 6, cy + 8), fill=(255, 200, 110, 255))
        k = keys[i]
        tw = d.textlength(k, font=f_key)
        d.text((sx * SS2 + (slot_w * SS2 - tw) / 2, (y0 + slot_h + 5) * SS2), k, font=f_key, fill=(216, 204, 178, 235))

    # small buff circles above the bar
    buffs = [(438, 632, (238, 190, 110)), (466, 632, (206, 120, 96)), (494, 632, (88, 176, 236))]
    for (bx, by, col) in buffs:
        d.ellipse(R(bx - 13, by - 13, bx + 13, by + 13), fill=(22, 24, 30, 235), outline=gold, width=2 * SS2)
        d.ellipse(R(bx - 7, by - 7, bx + 7, by + 7), fill=col + (255,))
    for (bx, by) in [(778, 632), (806, 632)]:
        d.ellipse(R(bx - 13, by - 13, bx + 13, by + 13), fill=(22, 24, 30, 235), outline=gold, width=2 * SS2)
        d.ellipse(R(bx - 7, by - 7, bx + 7, by + 7), fill=(172, 54, 54, 255))

    # ---- minimap top-right ----
    mx0, my0, mx1, my1 = 1092, 14, 1266, 116
    d.rectangle(R(mx0, my0, mx1, my1), fill=(14, 18, 24, 215), outline=gold_d, width=2 * SS2)
    d.line(P2([(mx0 + 14, my0 + 86), (mx0 + 62, my0 + 54), (mx0 + 96, my0 + 64), (mx0 + 128, my0 + 38), (mx0 + 156, my0 + 46)], SS2), fill=(118, 136, 156, 235), width=3 * SS2)
    d.line(P2([(mx0 + 62, my0 + 54), (mx0 + 70, my0 + 24), (mx0 + 104, my0 + 18)], SS2), fill=(96, 112, 130, 210), width=2 * SS2)
    d.line(P2([(mx0 + 96, my0 + 64), (mx0 + 112, my0 + 92), (mx0 + 148, my0 + 94)], SS2), fill=(96, 112, 130, 210), width=2 * SS2)
    for (px, py) in [(mx0 + 62, my0 + 54), (mx0 + 104, my0 + 20), (mx0 + 148, my0 + 42)]:
        d.ellipse(R(px - 4, py - 4, px + 4, py + 4), fill=(236, 66, 54, 100))
        d.ellipse(R(px - 2.2, py - 2.2, px + 2.2, py + 2.2), fill=(255, 96, 80, 255))
    d.ellipse(R(mx0 + 92, my0 + 40, mx0 + 100, my0 + 48), fill=(112, 224, 128, 255))

    f_small = font("segoeui.ttf", 9 * SS2)
    d.text(((mx0 + 8) * SS2, (my1 - 14) * SS2), "NIGHT DISTRICT", font=f_small, fill=(170, 160, 140, 210))

    out = img.resize((W, H), Image.LANCZOS)
    out.save(os.path.join(OUT, "hud.png"))
    print("hud.png", os.path.getsize(os.path.join(OUT, "hud.png")))


def P2(pts, ss):
    return [(x * ss, y * ss) for x, y in pts]


def build_hud_fill():
    # 256x128: left 128x128 = red orb liquid, right 128x128 = blue orb liquid
    img = Image.new("RGBA", (256, 128), (0, 0, 0, 0))
    for half, (hi, mid, lo) in enumerate([((236, 90, 70), (176, 34, 34), (84, 12, 16)), ((110, 170, 255), (44, 92, 214), (18, 30, 96))]):
        ox = half * 128
        for y in range(128):
            t = y / 127.0
            if t < 0.45:
                k = t / 0.45
                c = tuple(int(hi[i] + (mid[i] - hi[i]) * k) for i in range(3))
            else:
                k = (t - 0.45) / 0.55
                c = tuple(int(mid[i] + (lo[i] - mid[i]) * k) for i in range(3))
            for x in range(128):
                # spherical edge darkening
                dx = (x - 63.5) / 64.0
                dy = (y - 63.5) / 64.0
                r = math.sqrt(dx * dx + dy * dy)
                shade = 1.0 - 0.55 * max(0.0, r - 0.62) / 0.38
                img.putpixel((ox + x, y), (int(c[0] * shade), int(c[1] * shade), int(c[2] * shade), 255))
        # surface highlight band (bright meniscus at the top 6 px of the liquid, moves with the quad)
        d = ImageDraw.Draw(img)
        d.rectangle([ox + 2, 0, ox + 125, 2], fill=tuple(min(255, hi[i] + 40) for i in range(3)) + (200,))
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, 1, 127], fill=(0, 0, 0, 0))
    d.rectangle([129, 0, 130, 127], fill=(0, 0, 0, 0))
    img.save(os.path.join(OUT, "hud_fill.png"))
    print("hud_fill.png", os.path.getsize(os.path.join(OUT, "hud_fill.png")))


def build_cast_bar(name, label):
    SS3 = 4
    w, h = 280, 44
    img = Image.new("RGBA", (w * SS3, h * SS3), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    f = font("georgiab.ttf", 13 * SS3)
    tw = d.textlength(label, font=f)
    # label with dark shadow
    d.text(((w * SS3 - tw) / 2 + SS3, 2 * SS3 + SS3), label, font=f, fill=(6, 8, 10, 220))
    d.text(((w * SS3 - tw) / 2, 2 * SS3), label, font=f, fill=(238, 228, 200, 250))
    # frame (transparent window inside so the fill quad behind is visible)
    x0, y0, x1, y1 = 38, 24, 242, 38
    d.rectangle([x0 * SS3, y0 * SS3, x1 * SS3, y0 * SS3 + 2 * SS3], fill=(162, 132, 80, 255))
    d.rectangle([x0 * SS3, (y1 - 2) * SS3, x1 * SS3, y1 * SS3], fill=(162, 132, 80, 255))
    d.rectangle([x0 * SS3, y0 * SS3, x0 * SS3 + 2 * SS3, y1 * SS3], fill=(162, 132, 80, 255))
    d.rectangle([(x1 - 2) * SS3, y0 * SS3, x1 * SS3, y1 * SS3], fill=(162, 132, 80, 255))
    # end caps
    for cx in (x0 - 6, x1 + 2):
        d.polygon([(cx * SS3, (y0 + y1) * 0.5 * SS3 - 5 * SS3), ((cx + 4) * SS3, (y0 + y1) * 0.5 * SS3), (cx * SS3, (y0 + y1) * 0.5 * SS3 + 5 * SS3), ((cx + 4) * SS3, (y0 + y1) * 0.5 * SS3)], fill=(194, 162, 100, 255))
    out = img.resize((w, h), Image.LANCZOS)
    out.save(os.path.join(OUT, name))
    print(name, os.path.getsize(os.path.join(OUT, name)))


if __name__ == "__main__":
    build_street()
    build_fx()
    build_hud()
    build_hud_fill()
    build_cast_bar("cast_white_lash.png", "White Lash")
    build_cast_bar("cast_chain_storm.png", "Chain Storm")
    print("done")
