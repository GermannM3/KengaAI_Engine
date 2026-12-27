# -*- coding: utf-8 -*-
"""Grade the Blender street render toward the reference look: bloom, cool slate grade, fog,
vignette, fine rain streaks, grain. Usage: python post_street.py <in.png> <out.png>"""
import sys, math, random
import numpy as np
from PIL import Image, ImageFilter, ImageDraw

src, dst = sys.argv[1], sys.argv[2]
im = Image.open(src).convert('RGB')
W, H = im.size
a = np.asarray(im).astype(np.float32) / 255.0
lum = 0.2126 * a[:, :, 0] + 0.7152 * a[:, :, 1] + 0.0722 * a[:, :, 2]

# ---- bloom from bright areas
k = np.clip((lum - 0.58) / 0.42, 0.0, 1.0) ** 1.3
bright = Image.fromarray(np.clip(a * k[:, :, None] * 255.0, 0, 255).astype(np.uint8))
bl = np.zeros_like(a)
for rad, wgt in ((4, 0.55), (14, 0.50), (38, 0.42), (80, 0.30)):
    b = np.asarray(bright.filter(ImageFilter.GaussianBlur(rad))).astype(np.float32) / 255.0
    bl += b * wgt
out = 1.0 - (1.0 - a) * (1.0 - np.clip(bl, 0, 1))

# ---- cool slate grade (shadows blue, highlights preserved)
lum = 0.2126 * out[:, :, 0] + 0.7152 * out[:, :, 1] + 0.0722 * out[:, :, 2]
grey = lum[:, :, None]
out = out * 0.86 + grey * 0.14                      # slight desaturation
out *= np.array([0.90, 0.99, 1.12], dtype=np.float32)
shadow = np.clip(1.0 - lum * 1.6, 0.0, 1.0)[:, :, None]
out += shadow * np.array([0.004, 0.016, 0.036], dtype=np.float32)
# gentle S-curve for contrast
out = np.clip(out, 0, 1)
out = out ** 1.10
out = out * 0.90
lum2 = 0.2126 * out[:, :, 0] + 0.7152 * out[:, :, 1] + 0.0722 * out[:, :, 2]

# ---- fog / haze: cooler and denser toward the top (far side)
yy = np.linspace(0.0, 1.0, H, dtype=np.float32)[:, None]
fog_top = np.clip(1.0 - yy / 0.42, 0.0, 1.0) ** 1.6 * 0.26
x = np.linspace(0.0, 1.0, W, dtype=np.float32)[None, :]
fog_side = (np.abs(x - 0.5) * 2.0) ** 2 * 0.10
fog = np.clip(fog_top + fog_side, 0.0, 0.6)[:, :, None]
out = out * (1.0 - fog) + np.array([0.20, 0.27, 0.34], dtype=np.float32) * fog

# ---- rain streaks (baked layer; the demo adds animated rain on top)
rnd = random.Random(11)
rl = Image.new('RGBA', (W, H), (0, 0, 0, 0))
dr = ImageDraw.Draw(rl)
for _ in range(340):
    x0 = rnd.uniform(-40, W + 40)
    y0 = rnd.uniform(-20, H)
    ln = rnd.uniform(14, 62)
    al = int(255 * rnd.uniform(0.035, 0.11))
    dr.line([(x0, y0), (x0 - ln * 0.22, y0 + ln)], fill=(200, 224, 255, al), width=1)
rl = rl.filter(ImageFilter.GaussianBlur(0.35))

# ---- vignette + grain composed in PIL
out8 = Image.fromarray(np.clip(out * 255.0, 0, 255).astype(np.uint8))
out8 = Image.alpha_composite(out8.convert('RGBA'), rl).convert('RGB')
arr = np.asarray(out8).astype(np.float32) / 255.0
cx, cy = (W - 1) / 2.0, (H - 1) / 2.0
gx = (np.arange(W, dtype=np.float32) - cx) / cx
gy = (np.arange(H, dtype=np.float32) - cy) / cy
r = np.sqrt(gx[None, :] ** 2 + gy[:, None] ** 2) / 1.414
vig = 1.0 - 0.62 * np.clip(r, 0, 1) ** 2.1
arr *= vig[:, :, None]
rng = np.random.default_rng(43)
arr += rng.normal(0, 0.011, (H, W, 1)).astype(np.float32)
arr = np.clip(arr, 0, 1)
Image.fromarray((arr * 255.0 + 0.5).astype(np.uint8)).save(dst)
m = arr.mean(axis=(0, 1)) * 255
print('saved', dst, 'mean RGB', [round(float(v), 1) for v in m], 'lum', round(float((0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2])), 1))
