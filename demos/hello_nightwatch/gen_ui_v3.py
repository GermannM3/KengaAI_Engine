# -*- coding: utf-8 -*-
"""Extra UI pieces for hello_nightwatch v3 (interior loot + boss scene): label_loot.png,
boss_name.png, panel_inventory.png. Run from the demo directory: python gen_ui_v3.py"""
import os, math, random
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "assets")
FD = r"C:\Windows\Fonts"


def font(name, size):
    for n in (name, "segoeui.ttf", "arial.ttf"):
        p = os.path.join(FD, n)
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()


def make_label(name, text, w, h, size, color, border=True, bg_alpha=170):
    S = 3
    im = Image.new("RGBA", (w * S, h * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    if bg_alpha > 0:
        d.rounded_rectangle([0, 0, w * S - 1, h * S - 1], radius=4 * S, fill=(8, 10, 14, bg_alpha))
    f = font("georgiab.ttf", size * S)
    tw = d.textlength(text, font=f)
    x = (w * S - tw) / 2
    y = (h * S - size * S * 1.25) / 2 - 1 * S
    d.text((x + S, y + S), text, font=f, fill=(4, 5, 7, 220))
    d.text((x, y), text, font=f, fill=color)
    if border:
        d.line([(10 * S, h * S - 2 * S), (w * S - 10 * S, h * S - 2 * S)], fill=(176, 142, 84, 220), width=S)
    out = im.resize((w, h), Image.LANCZOS)
    out.save(os.path.join(OUT, name), optimize=True)
    print(name, os.path.getsize(os.path.join(OUT, name)))


def make_panel():
    W, H = 410, 546
    S = 2
    im = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    gold = (166, 134, 82, 255)
    gold_d = (92, 74, 46, 255)
    # backing
    d.rectangle([0, 0, W * S - 1, H * S - 1], fill=(14, 16, 21, 232))
    d.rectangle([0, 0, W * S - 1, H * S - 1], outline=gold_d, width=2 * S)
    d.rectangle([4 * S, 4 * S, (W - 4) * S, (H - 4) * S], outline=(70, 58, 38, 255), width=S)
    # title
    f_title = font("georgiab.ttf", 14 * S)
    t = "MAGICAL ANOMALY"
    tw = d.textlength(t, font=f_title)
    d.text(((W * S - tw) / 2, 12 * S), t, font=f_title, fill=(226, 214, 190, 250))
    d.line([(16 * S, 36 * S), ((W - 16) * S, 36 * S)], fill=gold_d, width=S)
    # character well
    cx0, cy0, cw, ch = 18, 46, 178, 250
    d.rectangle([cx0 * S, cy0 * S, (cx0 + cw) * S, (cy0 + ch) * S], fill=(22, 26, 34, 255), outline=gold_d, width=S)
    # radial glow behind the hero
    glow = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    dg = ImageDraw.Draw(glow)
    dg.ellipse([(cx0 + 20) * S, (cy0 + 60) * S, (cx0 + cw - 20) * S, (cy0 + ch - 30) * S], fill=(60, 110, 190, 90))
    glow = glow.filter(ImageFilter.GaussianBlur(22 * S))
    im = Image.alpha_composite(im, glow)
    d = ImageDraw.Draw(im)
    hero_path = os.path.join(OUT, "hero_idle.png")
    if os.path.exists(hero_path):
        h = Image.open(hero_path).convert("RGBA")
        scale = min((cw - 26) / h.width, (ch - 20) / h.height)
        hh = h.resize((max(1, int(h.width * scale)), max(1, int(h.height * scale))), Image.LANCZOS)
        px = (cx0 + cw // 2) * S - hh.width // 2
        py = (cy0 + ch - 10) * S - hh.height
        im.alpha_composite(hh, (px, py))
        d = ImageDraw.Draw(im)
    # equipment slots around the hero well (right column + top)
    def slot(x, y, s, col, icon):
        d.rectangle([x * S, y * S, (x + s) * S, (y + s) * S], fill=(18, 20, 26, 240), outline=(96, 82, 54, 255), width=S)
        d.rectangle([(x + 3) * S, (y + 3) * S, (x + s - 3) * S, (y + s - 3) * S], outline=(44, 40, 34, 255), width=S)
        mx, my = (x + s / 2) * S, (y + s / 2) * S
        rr = s * 0.26 * S
        if icon == 'sword':
            d.line([(mx - rr, my + rr), (mx + rr, my - rr)], fill=col, width=4 * S)
            d.line([(mx - rr * 1.2, my + rr * 0.5), (mx - rr * 0.5, my + rr * 1.2)], fill=(150, 110, 60, 255), width=3 * S)
        elif icon == 'armor':
            d.polygon([(mx - rr, my - rr), (mx + rr, my - rr), (mx + rr * 1.15, my + rr * 0.4), (mx, my + rr * 1.25), (mx - rr * 1.15, my + rr * 0.4)], fill=col)
        elif icon == 'boots':
            d.rectangle([mx - rr, my - rr, mx + rr * 0.2, my + rr], fill=col)
            d.rectangle([mx - rr, my + rr * 0.3, mx + rr * 1.2, my + rr], fill=col)
        elif icon == 'gloves':
            d.ellipse([mx - rr, my - rr, mx + rr, my + rr * 0.6], fill=col)
            d.rectangle([mx - rr, my, mx - rr * 0.3, my + rr * 1.2], fill=col)
        elif icon == 'ring':
            d.ellipse([mx - rr, my - rr, mx + rr, my + rr], outline=col, width=3 * S)
            d.ellipse([mx - rr * 0.3, my - rr * 1.15, mx + rr * 0.3, my - rr * 0.55], fill=(200, 220, 255, 255))
        elif icon == 'potion':
            d.ellipse([mx - rr * 0.8, my - rr * 0.4, mx + rr * 0.8, my + rr * 1.2], fill=col)
            d.rectangle([mx - rr * 0.3, my - rr * 1.2, mx + rr * 0.3, my - rr * 0.3], fill=(150, 150, 160, 255))
        else:
            d.rectangle([mx - rr, my - rr, mx + rr, my + rr], fill=col)

    slot(cx0 + cw - 58, cy0 + 8, 50, (196, 200, 210, 255), 'sword')
    slot(208, 46, 62, (110, 124, 150, 255), 'armor')
    slot(280, 46, 56, (90, 80, 70, 255), 'boots')
    slot(344, 46, 52, (120, 100, 80, 255), 'gloves')
    slot(208, 116, 58, (150, 130, 80, 255), 'ring')
    slot(274, 116, 58, (70, 70, 78, 255), 'ring')
    slot(208, 182, 58, (200, 60, 50, 255), 'potion')
    slot(276, 182, 58, (60, 110, 200, 255), 'potion')
    d.text((342 * S, 120 * S), "HP", font=font("segoeui.ttf", 10 * S), fill=(190, 170, 140, 220))
    d.text((342 * S, 188 * S), "MP", font=font("segoeui.ttf", 10 * S), fill=(190, 170, 140, 220))

    # inventory tabs
    d.rectangle([18 * S, 306 * S, 130 * S, 330 * S], fill=(46, 38, 26, 255), outline=gold, width=S)
    d.text((26 * S, 310 * S), "INVENTORY", font=font("segoeui.ttf", 11 * S), fill=(236, 222, 190, 250))
    d.rectangle([136 * S, 306 * S, 232 * S, 330 * S], fill=(22, 22, 26, 255), outline=gold_d, width=S)
    d.text((144 * S, 310 * S), "STASH", font=font("segoeui.ttf", 11 * S), fill=(160, 150, 134, 230))
    # item grid 7 x 3
    gx0, gy0, cell, gap = 18, 340, 48, 6
    icons = ['sword', 'potion', 'ring', 'armor', 'potion', 'boots', 'gloves',
             'potion', 'sword', 'ring', None, 'potion', 'potion', None,
             'ring', None, 'ring', 'ring', None, None, None]
    cols = [(196, 200, 210), (200, 60, 50), (150, 130, 80), (110, 124, 150), (60, 110, 200), (90, 80, 70), (120, 100, 80)]
    for i in range(21):
        x = gx0 + (i % 7) * (cell + gap)
        y = gy0 + (i // 7) * (cell + gap)
        d.rectangle([x * S, y * S, (x + cell) * S, (y + cell) * S], fill=(20, 22, 28, 240), outline=(70, 60, 42, 255), width=S)
        ic = icons[i]
        if ic:
            col = cols[i % len(cols)] + (255,)
            mx, my, rr = (x + cell / 2) * S, (y + cell / 2) * S, cell * 0.27 * S
            if ic == 'sword':
                d.line([(mx - rr, my + rr), (mx + rr, my - rr)], fill=col, width=4 * S)
            elif ic == 'potion':
                d.ellipse([mx - rr * 0.8, my - rr * 0.35, mx + rr * 0.8, my + rr * 1.15], fill=col)
                d.rectangle([mx - rr * 0.3, my - rr * 1.15, mx + rr * 0.4, my - rr * 0.3], fill=(160, 160, 170, 255))
            elif ic == 'ring':
                d.ellipse([mx - rr, my - rr, mx + rr, my + rr], outline=col, width=3 * S)
            elif ic == 'armor':
                d.polygon([(mx - rr, my - rr), (mx + rr, my - rr), (mx + rr * 1.15, my + rr * 0.4), (mx, my + rr * 1.25), (mx - rr * 1.15, my + rr * 0.4)], fill=col)
            elif ic == 'boots':
                d.rectangle([mx - rr, my - rr, mx + rr * 0.2, my + rr], fill=col)
                d.rectangle([mx - rr, my + rr * 0.3, mx + rr * 1.2, my + rr], fill=col)
            else:
                d.ellipse([mx - rr, my - rr, mx + rr, my + rr * 0.6], fill=col)
    # gold row
    d.line([(18 * S, 506 * S), ((W - 18) * S, 506 * S)], fill=gold_d, width=S)
    f_g = font("segoeui.ttf", 12 * S)
    d.ellipse([22 * S, 516 * S, 36 * S, 530 * S], fill=(214, 176, 80, 255))
    d.text((44 * S, 516 * S), "1 240", font=f_g, fill=(232, 214, 160, 250))
    d.text((150 * S, 516 * S), "0 / 42", font=f_g, fill=(170, 160, 140, 230))
    d.ellipse([250 * S, 516 * S, 264 * S, 530 * S], fill=(214, 176, 80, 255))
    d.text((272 * S, 516 * S), "48 398 500", font=f_g, fill=(232, 214, 160, 250))
    out = im.resize((W, H), Image.LANCZOS)
    out.save(os.path.join(OUT, "panel_inventory.png"), optimize=True)
    print("panel_inventory.png", os.path.getsize(os.path.join(OUT, "panel_inventory.png")))


if __name__ == "__main__":
    make_label("label_loot.png", "Inquisition Blade", 280, 38, 15, (244, 232, 206, 252))
    make_label("boss_name.png", "A L P H A   G H O U L", 300, 26, 12, (232, 190, 170, 250), border=False, bg_alpha=0)
    make_panel()
