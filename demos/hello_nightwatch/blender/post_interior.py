# -*- coding: utf-8 -*-
"""Grade the interior render: stronger bloom for neon, deep cool shadows, red accents, vignette, grain."""
import sys
import numpy as np
from PIL import Image, ImageFilter

src, dst = sys.argv[1], sys.argv[2]
im = Image.open(src).convert('RGB')
W, H = im.size
a = np.asarray(im).astype(np.float32) / 255.0
lum = 0.2126 * a[:, :, 0] + 0.7152 * a[:, :, 1] + 0.0722 * a[:, :, 2]
k = np.clip((lum - 0.45) / 0.55, 0.0, 1.0) ** 1.1
bright = Image.fromarray(np.clip(a * k[:, :, None] * 255.0, 0, 255).astype(np.uint8))
bl = np.zeros_like(a)
for rad, wgt in ((4, 0.6), (14, 0.55), (36, 0.5), (78, 0.36)):
    bl += np.asarray(bright.filter(ImageFilter.GaussianBlur(rad))).astype(np.float32) / 255.0 * wgt
out = 1.0 - (1.0 - a) * (1.0 - np.clip(bl, 0, 1))
lum = 0.2126 * out[:, :, 0] + 0.7152 * out[:, :, 1] + 0.0722 * out[:, :, 2]
out = out * 0.84 + lum[:, :, None] * 0.16
out *= np.array([0.94, 0.97, 1.06], dtype=np.float32)
shadow = np.clip(1.0 - lum * 1.7, 0.0, 1.0)[:, :, None]
out += shadow * np.array([0.006, 0.014, 0.030], dtype=np.float32)
out = np.clip(out, 0, 1) ** 1.08 * 0.94
# vignette
cx, cy = (W - 1) / 2.0, (H - 1) / 2.0
gx = (np.arange(W, dtype=np.float32) - cx) / cx
gy = (np.arange(H, dtype=np.float32) - cy) / cy
r = np.sqrt(gx[None, :] ** 2 + gy[:, None] ** 2) / 1.414
vig = 1.0 - 0.70 * np.clip(r, 0, 1) ** 2.0
out *= vig[:, :, None]
rng = np.random.default_rng(77)
out += rng.normal(0, 0.012, (H, W, 1)).astype(np.float32)
out = np.clip(out, 0, 1)
Image.fromarray((out * 255.0 + 0.5).astype(np.uint8)).save(dst)
m = out.mean(axis=(0, 1)) * 255
print('saved', dst, 'mean RGB', [round(float(v), 1) for v in m])
