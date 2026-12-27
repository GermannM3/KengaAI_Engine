# -*- coding: utf-8 -*-
"""Blender (Cycles/OptiX) night intersection plate for hello_nightwatch.
Run: blender -b --python blender_street.py -- <out.png> [res_x res_y samples]
World axes: X east, Y north, Z up. Camera looks from the south-east (isometric-ish)."""
import bpy, math, random, sys, os
import numpy as np
from mathutils import Vector

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
OUT = argv[0] if argv else 'street_blender.png'
RX = int(argv[1]) if len(argv) > 1 else 1280
RY = int(argv[2]) if len(argv) > 2 else 720
SPP = int(argv[3]) if len(argv) > 3 else 96

random.seed(7)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

# ---------------- render settings ----------------
scene.render.engine = 'CYCLES'
prefs = bpy.context.preferences.addons['cycles'].preferences
prefs.compute_device_type = 'OPTIX'
prefs.get_devices()
for d in prefs.devices:
    d.use = d.type in ('OPTIX', 'CUDA')
scene.cycles.device = 'GPU'
scene.cycles.samples = SPP
scene.cycles.use_adaptive_sampling = True
scene.cycles.adaptive_threshold = 0.02
scene.cycles.use_denoising = True
try:
    scene.cycles.denoiser = 'OPTIX'
except Exception:
    pass
scene.cycles.max_bounces = 6
scene.cycles.glossy_bounces = 4
scene.cycles.diffuse_bounces = 2
scene.cycles.transmission_bounces = 2
scene.cycles.volume_bounces = 0
scene.render.resolution_x = RX
scene.render.resolution_y = RY
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGB'
scene.render.filepath = OUT
scene.view_settings.view_transform = 'AgX'
try:
    scene.view_settings.look = 'AgX - Medium High Contrast'
except Exception as e:
    print('look not set', e)
scene.view_settings.exposure = 0.35


# ---------------- helpers ----------------
def new_mat(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes.get('Principled BSDF')
    return m, nt, bsdf


def set_in(bsdf, **kw):
    names = {
        'base': 'Base Color', 'metal': 'Metallic', 'rough': 'Roughness', 'ior': 'IOR',
        'alpha': 'Alpha', 'emit': 'Emission Color', 'estr': 'Emission Strength',
        'coat': 'Coat Weight', 'coat_rough': 'Coat Roughness', 'spec': 'Specular IOR Level',
        'trans': 'Transmission Weight',
    }
    for k, v in kw.items():
        key = names.get(k, k)
        if key in bsdf.inputs:
            bsdf.inputs[key].default_value = v if not (isinstance(v, tuple) and len(v) == 3) else (v[0], v[1], v[2], 1.0)


def simple_mat(name, base, rough=0.5, metal=0.0, emit=None, estr=0.0, coat=0.0, coat_rough=0.05, spec=0.5):
    m, nt, b = new_mat(name)
    set_in(b, base=(base[0], base[1], base[2], 1.0), rough=rough, metal=metal, coat=coat, coat_rough=coat_rough, spec=spec)
    if emit is not None:
        set_in(b, emit=(emit[0], emit[1], emit[2], 1.0), estr=estr)
    return m


def add_box(name, x, y, z, sx, sy, sz, mat, rot_z=0.0, bevel=0.0, parent=None):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=(x, y, z))
    o = bpy.context.active_object
    o.name = name
    o.scale = (sx, sy, sz)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    if rot_z:
        o.rotation_euler = (0, 0, rot_z)
    o.data.materials.append(mat)
    if bevel > 0:
        md = o.modifiers.new('bev', 'BEVEL')
        md.width = bevel
        md.segments = 3
        md.limit_method = 'ANGLE'
    if parent is not None:
        o.parent = parent
    return o


def add_cyl(name, x, y, z, r, h, mat, segs=20, rot=(0, 0, 0), parent=None):
    bpy.ops.mesh.primitive_cylinder_add(vertices=segs, radius=r, depth=h, location=(x, y, z), rotation=rot)
    o = bpy.context.active_object
    o.name = name
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    if parent is not None:
        o.parent = parent
    return o


def add_sphere(name, x, y, z, r, mat, segs=20, parent=None):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=segs, ring_count=max(8, segs // 2), radius=r, location=(x, y, z))
    o = bpy.context.active_object
    o.name = name
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    if parent is not None:
        o.parent = parent
    return o


def add_light(name, kind, x, y, z, color, power, rot=(0, 0, 0), size=0.5, spot_size=None, blend=0.5, parent=None):
    ld = bpy.data.lights.new(name, kind)
    ld.color = color
    ld.energy = power
    if kind == 'AREA':
        ld.size = size
    if kind == 'SPOT' and spot_size is not None:
        ld.spot_size = spot_size
        ld.spot_blend = blend
    if kind == 'POINT':
        ld.shadow_soft_size = size
    o = bpy.data.objects.new(name, ld)
    scene.collection.objects.link(o)
    o.location = (x, y, z)
    o.rotation_euler = rot
    if parent is not None:
        o.parent = parent
    return o


def make_image_mat(name, arr, estr=4.0):
    """arr: HxWx3 float numpy 0..1 -> emissive textured material."""
    h, w, _ = arr.shape
    img = bpy.data.images.new(name + '_img', width=w, height=h)
    rgba = np.ones((h, w, 4), dtype=np.float32)
    rgba[:, :, :3] = arr[::-1, :, :]
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    m, nt, b = new_mat(name)
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.image = img
    tex.interpolation = 'Linear'
    nt.links.new(tex.outputs['Color'], b.inputs['Emission Color'])
    set_in(b, base=(0.02, 0.02, 0.02, 1.0), estr=estr, rough=0.3)
    return m


# ---------------- world ----------------
world = bpy.data.worlds.new('W')
scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes['Background']
bg.inputs['Color'].default_value = (0.020, 0.034, 0.058, 1.0)
bg.inputs['Strength'].default_value = 0.8

# ---------------- materials ----------------
asphalt, nt, b = new_mat('asphalt')
set_in(b, base=(0.020, 0.026, 0.034, 1.0), rough=0.3, spec=0.9, coat=0.55, coat_rough=0.045)
tc = nt.nodes.new('ShaderNodeTexCoord')
noise = nt.nodes.new('ShaderNodeTexNoise')
noise.inputs['Scale'].default_value = 0.55
noise.inputs['Detail'].default_value = 5.0
noise.inputs['Roughness'].default_value = 0.62
nt.links.new(tc.outputs['Object'], noise.inputs['Vector'])
ramp = nt.nodes.new('ShaderNodeValToRGB')
ramp.color_ramp.elements[0].position = 0.44
ramp.color_ramp.elements[0].color = (0.018, 0.018, 0.018, 1)
ramp.color_ramp.elements[1].position = 0.60
ramp.color_ramp.elements[1].color = (0.30, 0.30, 0.30, 1)
nt.links.new(noise.outputs['Fac'], ramp.inputs['Fac'])
nt.links.new(ramp.outputs['Color'], b.inputs['Roughness'])
noise2 = nt.nodes.new('ShaderNodeTexNoise')
noise2.inputs['Scale'].default_value = 26.0
noise2.inputs['Detail'].default_value = 3.0
nt.links.new(tc.outputs['Object'], noise2.inputs['Vector'])
bump = nt.nodes.new('ShaderNodeBump')
bump.inputs['Strength'].default_value = 0.12
bump.inputs['Distance'].default_value = 0.02
nt.links.new(noise2.outputs['Fac'], bump.inputs['Height'])
nt.links.new(bump.outputs['Normal'], b.inputs['Normal'])

paint_white = simple_mat('paint_white', (0.30, 0.32, 0.34), rough=0.32, spec=0.8, coat=0.3)
paint_worn = simple_mat('paint_worn', (0.21, 0.23, 0.25), rough=0.40, spec=0.7, coat=0.2)
sidewalk, nt, b = new_mat('sidewalk')
set_in(b, base=(0.045, 0.055, 0.068, 1.0), rough=0.42, spec=0.7, coat=0.3, coat_rough=0.12)
tc = nt.nodes.new('ShaderNodeTexCoord')
brick = nt.nodes.new('ShaderNodeTexBrick')
brick.inputs['Scale'].default_value = 0.9
brick.inputs['Mortar Size'].default_value = 0.015
brick.inputs['Color1'].default_value = (0.050, 0.062, 0.076, 1)
brick.inputs['Color2'].default_value = (0.034, 0.043, 0.054, 1)
brick.inputs['Mortar'].default_value = (0.012, 0.016, 0.022, 1)
nt.links.new(tc.outputs['Object'], brick.inputs['Vector'])
nt.links.new(brick.outputs['Color'], b.inputs['Base Color'])
curb = simple_mat('curb', (0.085, 0.10, 0.118), rough=0.4, spec=0.7, coat=0.2)
bldg_a = simple_mat('bldg_a', (0.062, 0.078, 0.098), rough=0.7, spec=0.35)
bldg_b = simple_mat('bldg_b', (0.050, 0.064, 0.082), rough=0.75, spec=0.35)
bldg_trim = simple_mat('bldg_trim', (0.090, 0.108, 0.130), rough=0.55, spec=0.45)
win_warm = simple_mat('win_warm', (0.02, 0.02, 0.02), rough=0.2, emit=(1.0, 0.72, 0.42), estr=2.4)
win_warm2 = simple_mat('win_warm2', (0.02, 0.02, 0.02), rough=0.2, emit=(1.0, 0.62, 0.30), estr=1.2)
win_cool = simple_mat('win_cool', (0.02, 0.02, 0.02), rough=0.2, emit=(0.55, 0.72, 1.0), estr=1.0)
win_dark = simple_mat('win_dark', (0.012, 0.016, 0.022), rough=0.08, spec=0.9, metal=0.3)
metal_dark = simple_mat('metal_dark', (0.025, 0.03, 0.036), rough=0.35, metal=0.8)
rubber = simple_mat('rubber', (0.012, 0.012, 0.014), rough=0.85)
lamp_emit = simple_mat('lamp_emit', (0.1, 0.08, 0.05), rough=0.3, emit=(1.0, 0.80, 0.52), estr=28.0)
red_emit = simple_mat('red_emit', (0.1, 0.01, 0.01), rough=0.3, emit=(1.0, 0.10, 0.06), estr=22.0)
head_emit = simple_mat('head_emit', (0.1, 0.1, 0.1), rough=0.2, emit=(0.82, 0.90, 1.0), estr=40.0)
blue_sign = simple_mat('blue_sign', (0.04, 0.12, 0.35), rough=0.35, emit=(0.08, 0.25, 0.75), estr=1.2)
glass_dark = simple_mat('glass_dark', (0.008, 0.012, 0.018), rough=0.05, spec=1.0, metal=0.2)
manhole = simple_mat('manhole', (0.02, 0.024, 0.028), rough=0.3, metal=0.7)


def ad_tex(kind):
    w, h = 96, 144
    a = np.zeros((h, w, 3), dtype=np.float32)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / (w - 1)
    v = yy / (h - 1)
    if kind == 0:
        a[:, :] = (0.93, 0.88, 0.80)
        circ = ((u - 0.5) ** 2 + (v - 0.32) ** 2) < 0.045
        a[circ] = (0.92, 0.32, 0.46)
        band = (v > 0.58) & (v < 0.72)
        a[band] = (0.16, 0.26, 0.48)
        band2 = (v > 0.78) & (v < 0.86) & (u > 0.15) & (u < 0.85)
        a[band2] = (0.35, 0.35, 0.42)
    else:
        grad = np.clip(1.0 - v * 0.9, 0.25, 1.0)
        a[:, :, 0] = 0.92 * grad
        a[:, :, 1] = 0.72 * grad
        a[:, :, 2] = 0.66 * grad
        circ = ((u - 0.5) ** 2 + (v - 0.3) ** 2) < 0.035
        a[circ] = (0.86, 0.20, 0.22)
        tri = (v > 0.45) & (np.abs(u - 0.5) < (v - 0.45) * 0.9)
        a[tri] = (0.14, 0.26, 0.46)
        band2 = (v > 0.82) & (v < 0.90) & (u > 0.12) & (u < 0.88)
        a[band2] = (0.86, 0.72, 0.30)
    return a


ad_a = make_image_mat('ad_a', ad_tex(0), estr=5.5)
ad_b = make_image_mat('ad_b', ad_tex(1), estr=5.5)

# ---------------- ground ----------------
add_box('ground', 0, 0, -0.1, 70, 70, 0.2, asphalt)

ROAD_Y0, ROAD_Y1 = -4.0, 1.6     # avenue along X
ROAD_X0, ROAD_X1 = -3.0, 2.6     # street along Y
CURB_H = 0.14

# sidewalk corner blocks (raised slabs) + curbs
def sidewalk_block(name, x0, x1, y0, y1):
    add_box(name, (x0 + x1) / 2, (y0 + y1) / 2, CURB_H / 2, x1 - x0, y1 - y0, CURB_H, sidewalk)
    # curb strips (lighter edge) along the road-facing sides
    add_box(name + '_c1', (x0 + x1) / 2, y0, CURB_H / 2 + 0.01, x1 - x0 + 0.16, 0.16, CURB_H + 0.02, curb) if y0 < ROAD_Y0 or y0 < ROAD_Y1 else None

def block(x0, x1, y0, y1, curb_n=False, curb_s=False, curb_w=False, curb_e=False):
    add_box('block', (x0 + x1) / 2, (y0 + y1) / 2, CURB_H / 2, x1 - x0, y1 - y0, CURB_H, sidewalk)
    if curb_s:
        add_box('curb', (x0 + x1) / 2, y0, CURB_H / 2 + 0.005, x1 - x0 + 0.2, 0.18, CURB_H + 0.01, curb)
    if curb_n:
        add_box('curb', (x0 + x1) / 2, y1, CURB_H / 2 + 0.005, x1 - x0 + 0.2, 0.18, CURB_H + 0.01, curb)
    if curb_w:
        add_box('curb', x0, (y0 + y1) / 2, CURB_H / 2 + 0.005, 0.18, y1 - y0, CURB_H + 0.01, curb)
    if curb_e:
        add_box('curb', x1, (y0 + y1) / 2, CURB_H / 2 + 0.005, 0.18, y1 - y0, CURB_H + 0.01, curb)

block(-24, ROAD_X0, ROAD_Y1, 18, curb_s=True, curb_e=True)       # NW
block(ROAD_X1, 24, ROAD_Y1, 18, curb_s=True, curb_w=True)        # NE
block(-24, ROAD_X0, -18, ROAD_Y0, curb_n=True, curb_e=True)      # SW
block(ROAD_X1, 24, -18, ROAD_Y0, curb_n=True, curb_w=True)       # SE

# ---------------- road markings ----------------
def mark(x, y, sx, sy, mat=paint_white, rz=0.0):
    return add_box('mark', x, y, 0.006, sx, sy, 0.006, mat, rot_z=rz)

# zebra across the avenue (west side): bars long in Y, repeated along X
for i in range(7):
    mark(-6.7 + i * 0.62, (ROAD_Y0 + ROAD_Y1) / 2, 0.40, 4.6, paint_worn if i % 3 == 1 else paint_white)
# zebra across the avenue (east side)
for i in range(7):
    mark(4.0 + i * 0.62, (ROAD_Y0 + ROAD_Y1) / 2, 0.40, 4.6, paint_worn if i % 4 == 2 else paint_white)
# zebra across the street (north side): bars long in X, repeated along Y
for i in range(7):
    mark((ROAD_X0 + ROAD_X1) / 2, 2.3 + i * 0.62, 4.8, 0.40, paint_worn if i % 3 == 0 else paint_white)
# zebra across the street (south side)
for i in range(7):
    mark((ROAD_X0 + ROAD_X1) / 2, -6.2 + i * 0.62, 4.8, 0.40, paint_worn if i % 4 == 1 else paint_white)
# dashed centre line of the avenue (outside the intersection)
for i in range(9):
    x = -21.0 + i * 2.2
    if -7.8 < x < 7.6:
        continue
    mark(x, (ROAD_Y0 + ROAD_Y1) / 2 - 0.0, 1.1, 0.13)
for i in range(8):
    y = -16.0 + i * 2.2
    if -7.0 < y < 4.6:
        continue
    mark((ROAD_X0 + ROAD_X1) / 2, y, 0.13, 1.1)
# stop lines
mark(-7.9, (ROAD_Y0 + ROAD_Y1) / 2, 0.32, 5.2)
mark(7.7, (ROAD_Y0 + ROAD_Y1) / 2, 0.32, 5.2)
mark((ROAD_X0 + ROAD_X1) / 2, 4.9, 5.2, 0.32)
mark((ROAD_X0 + ROAD_X1) / 2, -7.8, 5.2, 0.32)
# lane arrows (straight arrow made of shaft + head)
def arrow(x, y, ang, mat=paint_white):
    ca, sa = math.cos(ang), math.sin(ang)
    def P(lx, ly):
        return (x + lx * ca - ly * sa, y + lx * sa + ly * ca)
    px, py = P(0.0, 0.0)
    add_box('arr_shaft', px, py, 0.008, 1.1, 0.16, 0.008, mat, rot_z=ang)
    px, py = P(0.72, 0.0)
    add_box('arr_head', px, py, 0.008, 0.42, 0.16, 0.008, mat, rot_z=ang + 0.6)
    px, py = P(0.72, 0.0)
    add_box('arr_head2', px, py, 0.008, 0.42, 0.16, 0.008, mat, rot_z=ang - 0.6)
arrow(9.2, -2.4, 0.0)
arrow(9.2, -0.2, 0.0)
arrow(-9.6, -0.2, math.pi)

# manholes
for (mx, my) in [(0.9, -1.6), (-1.3, -2.7), (1.4, 0.1), (5.2, -1.9)]:
    add_cyl('manhole', mx, my, 0.012, 0.52, 0.024, manhole, segs=24)

# leaves / debris near SE corner and SW
leaf_mats = [simple_mat('leaf%d' % k, c, rough=0.6) for k, c in enumerate([(0.42, 0.32, 0.10), (0.34, 0.26, 0.09), (0.25, 0.20, 0.12), (0.5, 0.40, 0.14)])]
for _ in range(110):
    if random.random() < 0.6:
        lx = random.uniform(2.9, 8.5)
        ly = random.uniform(-7.2, -4.15)
    else:
        lx = random.uniform(-8.5, -3.1)
        ly = random.uniform(-7.6, -4.15)
    add_box('leaf', lx, ly, 0.01, random.uniform(0.10, 0.24), random.uniform(0.06, 0.13), 0.006, random.choice(leaf_mats), rot_z=random.uniform(0, 3.14))

# ---------------- buildings ----------------
def facade(name, x0, x1, y_front, depth, h, mat, floors, cols, z0=0.0, lit=0.72, win_w=0.78, win_h=1.12, ground_shop=True):
    yc = y_front + depth / 2
    add_box(name, (x0 + x1) / 2, yc, CURB_H + h / 2, x1 - x0, depth, h, mat)
    # roof cornice
    add_box(name + '_corn', (x0 + x1) / 2, y_front - 0.05, CURB_H + h - 0.15, x1 - x0 + 0.3, 0.3, 0.3, bldg_trim)
    add_box(name + '_corn2', (x0 + x1) / 2, y_front - 0.03, CURB_H + 3.3, x1 - x0 + 0.16, 0.2, 0.18, bldg_trim)
    # windows on the south facade
    span = (x1 - x0) - 2.0
    for r in range(floors):
        zc = CURB_H + 4.4 + r * ((h - 5.2) / max(1, floors))
        if zc + win_h > CURB_H + h - 0.4:
            continue
        for c in range(cols):
            xc = x0 + 1.0 + (c + 0.5) * span / cols
            roll = random.random()
            if roll < lit:
                wm = win_warm if random.random() < 0.75 else win_warm2
            elif roll < lit + 0.1:
                wm = win_cool
            else:
                wm = win_dark
            add_box(name + '_win', xc, y_front - 0.02, zc, win_w, 0.06, win_h, wm)
            add_box(name + '_winsill', xc, y_front - 0.06, zc - win_h / 2 - 0.05, win_w + 0.16, 0.12, 0.1, bldg_trim)
            add_box(name + '_winmull', xc, y_front - 0.045, zc, 0.05, 0.03, win_h, bldg_trim)
    if ground_shop:
        # shopfront strip: a few big warm windows + dark door
        n = max(2, cols // 2)
        span2 = (x1 - x0) - 1.6
        for c in range(n):
            xc = x0 + 0.8 + (c + 0.5) * span2 / n
            if c == n // 2:
                add_box(name + '_door', xc, y_front - 0.03, CURB_H + 1.15, 1.3, 0.08, 2.3, bldg_trim)
                add_box(name + '_doorw', xc, y_front - 0.06, CURB_H + 1.5, 0.9, 0.04, 1.2, win_warm2)
            else:
                add_box(name + '_shop', xc, y_front - 0.03, CURB_H + 1.45, 1.45, 0.06, 1.7, win_warm2 if c % 2 == 0 else win_cool)
    # warm spill from windows/shopfront onto the sidewalk
    add_light(name + '_spill', 'AREA', (x0 + x1) / 2, y_front - 1.4, CURB_H + 2.2, (1.0, 0.68, 0.40), 55.0, rot=(math.radians(70), 0, 0), size=min(8.0, (x1 - x0) * 0.7))


facade('bldgNW', -17.5, -4.8, 5.6, 8.0, 12.5, bldg_a, floors=4, cols=11, lit=0.7)
facade('bldgNW2', -25.0, -17.9, 4.6, 7.0, 9.0, bldg_b, floors=3, cols=6, lit=0.6)
facade('bldgNE', 4.4, 15.5, 5.1, 8.0, 10.0, bldg_b, floors=4, cols=9, lit=0.66)
facade('bldgNE2', 16.0, 25.0, 4.4, 7.0, 13.0, bldg_a, floors=4, cols=7, lit=0.72)
# warm bounce on facades
add_light('facade_fill_nw', 'AREA', -11.0, 2.5, 5.0, (1.0, 0.72, 0.48), 90.0, rot=(math.radians(105), 0, 0), size=9.0)
add_light('facade_fill_ne', 'AREA', 10.0, 2.2, 5.0, (0.95, 0.72, 0.52), 80.0, rot=(math.radians(105), 0, 0), size=9.0)
# low wall + fence hints at far right/left edges
add_box('lowwall', 9.9, 4.95, CURB_H + 0.45, 0.22, 0.22, 0.9, bldg_trim)

# ---------------- street furniture ----------------
def lamp(x, y, h=4.6, arm_dx=0.9, arm_dy=-0.9, power=420.0):
    add_cyl('pole', x, y, CURB_H + h / 2, 0.075, h, metal_dark, segs=12)
    add_box('pole_arm', x + arm_dx * 0.5, y + arm_dy * 0.5, CURB_H + h - 0.05, abs(arm_dx) + 0.1, abs(arm_dy) + 0.1, 0.09, metal_dark)
    hx, hy = x + arm_dx, y + arm_dy
    add_box('lamp_head', hx, hy, CURB_H + h - 0.16, 0.42, 0.42, 0.12, metal_dark)
    add_sphere('lamp_glow', hx, hy, CURB_H + h - 0.26, 0.13, lamp_emit, segs=14)
    add_light('lamp_light', 'POINT', hx, hy, CURB_H + h - 0.35, (1.0, 0.72, 0.44), power, size=0.22)

lamp(-7.6, 2.0, arm_dx=0.8, arm_dy=-0.8)
lamp(7.2, 2.0, arm_dx=-0.8, arm_dy=-0.8)
lamp(-8.2, -4.5, arm_dx=0.8, arm_dy=0.8)
lamp(7.8, -4.5, arm_dx=-0.8, arm_dy=0.8)
lamp(-15.5, 2.0, arm_dx=0.8, arm_dy=-0.8, power=300.0)
lamp(15.2, 1.9, arm_dx=-0.8, arm_dy=-0.8, power=300.0)
lamp(-15.0, -4.5, arm_dx=0.8, arm_dy=0.8, power=300.0)
lamp(15.5, -4.4, arm_dx=-0.8, arm_dy=0.8, power=300.0)


def bus_stop(name, x, y, rot, ad_mat, wide=3.8):
    """Shelter facing local -Y (toward the road)."""
    root = bpy.data.objects.new(name, None)
    scene.collection.objects.link(root)
    root.location = (x, y, CURB_H)
    root.rotation_euler = (0, 0, rot)
    add_box(name + '_roof', 0, 0, 2.55, wide, 1.5, 0.10, metal_dark, parent=root, bevel=0.03)
    for px in (-wide / 2 + 0.08, wide / 2 - 0.08):
        for py in (-0.62, 0.62):
            add_box(name + '_post', px, py, 1.27, 0.09, 0.09, 2.54, metal_dark, parent=root)
    add_box(name + '_back', 0, 0.66, 1.25, wide - 0.3, 0.04, 2.1, glass_dark, parent=root)
    add_box(name + '_bench', 0, 0.30, 0.48, wide - 1.4, 0.42, 0.08, metal_dark, parent=root)
    # lit ad panel at the right end
    ax = wide / 2 - 0.62
    add_box(name + '_adframe', ax, 0.0, 1.35, 1.05, 0.16, 1.95, metal_dark, parent=root)
    add_box(name + '_ad', ax, -0.085, 1.38, 0.92, 0.02, 1.72, ad_mat, parent=root)
    add_box(name + '_ad2', ax, 0.085, 1.38, 0.92, 0.02, 1.72, ad_mat, parent=root)
    # pink glow from the ad panel onto the pavement / wet road
    mx = x + math.cos(rot) * ax
    my = y + math.sin(rot) * ax
    add_light(name + '_adlight', 'POINT', mx, my - 0.5, CURB_H + 1.5, (1.0, 0.52, 0.62), 70.0, size=0.5)
    return root


bus_stop('busA', -5.6, 2.15, 0.0, ad_a)
bus_stop('busB', 5.4, 2.05, 0.0, ad_b, wide=4.2)

# traffic light + blue crossing signs
def traffic(x, y, rot=0.0, red=True):
    add_cyl('tl_pole', x, y, CURB_H + 1.9, 0.06, 3.8, metal_dark, segs=10)
    add_box('tl_head', x, y - 0.12, CURB_H + 3.45, 0.30, 0.22, 0.86, metal_dark)
    add_sphere('tl_red', x, y - 0.25, CURB_H + 3.70, 0.085, red_emit if red else lamp_emit, segs=12)
    add_light('tl_light', 'POINT', x, y - 0.5, CURB_H + 3.7, (1.0, 0.16, 0.10), 45.0, size=0.15)

traffic(2.9, 1.95, red=True)
traffic(-3.3, -4.3, red=True)

def sign(x, y, z=2.6):
    add_cyl('sign_pole', x, y, CURB_H + z / 2, 0.035, z, metal_dark, segs=8)
    add_box('sign', x, y - 0.03, CURB_H + z - 0.25, 0.62, 0.04, 0.62, blue_sign)

sign(3.4, 1.85, 3.0)
sign(12.6, 1.75, 3.0)

# ---------------- cars ----------------
def car(name, x, y, heading, color, taxi=False, lights_on=True, brake=False):
    root = bpy.data.objects.new(name, None)
    scene.collection.objects.link(root)
    root.location = (x, y, 0.0)
    root.rotation_euler = (0, 0, heading)
    paint = simple_mat(name + '_paint', color, rough=0.22, metal=0.65, coat=1.0, coat_rough=0.03)
    trim = simple_mat(name + '_trim', (0.015, 0.017, 0.02), rough=0.35, metal=0.3)
    add_box(name + '_body', 0, 0, 0.60, 4.25, 1.86, 0.60, paint, parent=root, bevel=0.16)
    add_box(name + '_hood', 1.42, 0, 0.93, 1.30, 1.68, 0.10, paint, parent=root, bevel=0.08)
    add_box(name + '_trunk', -1.55, 0, 0.94, 1.0, 1.68, 0.10, paint, parent=root, bevel=0.08)
    add_box(name + '_cabin', -0.28, 0, 1.17, 2.05, 1.58, 0.56, glass_dark, parent=root, bevel=0.20)
    add_box(name + '_roof', -0.34, 0, 1.46, 1.60, 1.44, 0.07, paint, parent=root, bevel=0.12)
    for px in (-1.36, 1.36):
        for py in (-0.93, 0.93):
            add_cyl(name + '_wheel', px, py, 0.35, 0.35, 0.26, rubber, segs=18, rot=(math.radians(90), 0, 0), parent=root)
            add_cyl(name + '_hub', px, py, 0.35, 0.17, 0.28, metal_dark, segs=12, rot=(math.radians(90), 0, 0), parent=root)
    add_box(name + '_bump_f', 2.14, 0, 0.42, 0.14, 1.86, 0.24, trim, parent=root, bevel=0.04)
    add_box(name + '_bump_r', -2.14, 0, 0.42, 0.14, 1.86, 0.24, trim, parent=root, bevel=0.04)
    for py in (-0.62, 0.62):
        add_sphere(name + '_head', 2.12, py, 0.76, 0.13, head_emit if lights_on else trim, segs=14, parent=root)
        add_box(name + '_tail', -2.115, py, 0.80, 0.05, 0.34, 0.12, red_emit if (brake or not lights_on) else trim, parent=root)
    if lights_on:
        hl = add_light(name + '_beam', 'SPOT', 2.25, 0.0, 0.78, (0.84, 0.92, 1.0), 520.0, rot=(0, math.radians(-80), 0), size=0.1, spot_size=math.radians(82), blend=0.65, parent=root)
    if brake or not lights_on:
        add_light(name + '_tailglow', 'POINT', -2.5, 0.0, 0.85, (1.0, 0.12, 0.08), 26.0, size=0.3, parent=root)
    if taxi:
        add_box(name + '_sign', -0.3, 0, 1.56, 0.5, 0.28, 0.14, lamp_emit, parent=root)
    return root


car('car_blue', -11.0, -1.4, 0.0, (0.05, 0.16, 0.42), lights_on=True)
car('car_gold', -13.6, 0.6, math.pi, (0.40, 0.27, 0.08), lights_on=False, brake=True)
car('car_olive', 11.6, -1.3, math.pi, (0.24, 0.24, 0.08), lights_on=True)
car('car_taxi', 1.35, -9.6, math.radians(-90), (0.62, 0.46, 0.08), taxi=True, lights_on=True)
car('car_grey', -16.4, 0.95, 0.0, (0.10, 0.12, 0.14), lights_on=False)
car('car_red', 16.8, -1.2, math.pi, (0.34, 0.07, 0.06), lights_on=False, brake=True)

# ---------------- global cool key light ----------------
add_light('sky_key', 'AREA', 2, 0, 26, (0.42, 0.58, 1.0), 950.0, size=28.0)
add_light('sky_fill', 'AREA', -10, -12, 16, (0.30, 0.42, 0.70), 420.0, size=20.0)

# ---------------- camera ----------------
cam_data = bpy.data.cameras.new('Cam')
cam_data.type = 'ORTHO'
cam_data.ortho_scale = 33.5
cam = bpy.data.objects.new('Cam', cam_data)
scene.collection.objects.link(cam)
target = Vector((0.6, 0.9, 0.9))
az = math.radians(34.0)
el = math.radians(50.0)
D = 46.0
loc = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * D
cam.location = loc
cam.rotation_euler = (target - loc).to_track_quat('-Z', 'Y').to_euler()
cam_data.clip_start = 1.0
cam_data.clip_end = 200.0
scene.camera = cam

print('BLENDER_STREET render', RX, RY, 'spp', SPP, '->', OUT)
bpy.ops.render.render(write_still=True)
print('BLENDER_STREET done', OUT)
