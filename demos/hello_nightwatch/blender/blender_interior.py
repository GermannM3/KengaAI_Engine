# -*- coding: utf-8 -*-
"""Blender (Cycles/OptiX) dark interior with red neon glyphs, benches, posters and debris
for hello_nightwatch (scene 2). Run: blender -b --python blender_interior.py -- <out.png> [W H spp]"""
import bpy, math, random, sys, os
import numpy as np
from mathutils import Vector

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
OUT = argv[0] if argv else 'interior_raw.png'
RX = int(argv[1]) if len(argv) > 1 else 1280
RY = int(argv[2]) if len(argv) > 2 else 720
SPP = int(argv[3]) if len(argv) > 3 else 72
random.seed(19)

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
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
scene.cycles.max_bounces = 5
scene.cycles.glossy_bounces = 3
scene.render.resolution_x = RX
scene.render.resolution_y = RY
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGB'
scene.render.filepath = OUT
scene.view_settings.view_transform = 'AgX'
try:
    scene.view_settings.look = 'AgX - Medium High Contrast'
except Exception:
    pass
scene.view_settings.exposure = 0.55


def new_mat(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    return m, m.node_tree, m.node_tree.nodes.get('Principled BSDF')


def set_in(b, **kw):
    names = {'base': 'Base Color', 'metal': 'Metallic', 'rough': 'Roughness', 'emit': 'Emission Color',
             'estr': 'Emission Strength', 'coat': 'Coat Weight', 'coat_rough': 'Coat Roughness', 'spec': 'Specular IOR Level'}
    for k, v in kw.items():
        key = names.get(k, k)
        if key in b.inputs:
            b.inputs[key].default_value = (v[0], v[1], v[2], 1.0) if isinstance(v, tuple) and len(v) == 3 else v


def smat(name, base, rough=0.5, metal=0.0, emit=None, estr=0.0, coat=0.0, coat_rough=0.05, spec=0.5):
    m, nt, b = new_mat(name)
    set_in(b, base=(base[0], base[1], base[2], 1.0), rough=rough, metal=metal, coat=coat, coat_rough=coat_rough, spec=spec)
    if emit is not None:
        set_in(b, emit=(emit[0], emit[1], emit[2], 1.0), estr=estr)
    return m


def add_box(name, x, y, z, sx, sy, sz, mat, rot_z=0.0, rot=(0, 0, 0), bevel=0.0):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=(x, y, z))
    o = bpy.context.active_object
    o.name = name
    o.scale = (sx, sy, sz)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    o.rotation_euler = rot if rot_z == 0.0 else (0, 0, rot_z)
    o.data.materials.append(mat)
    if bevel > 0:
        md = o.modifiers.new('bev', 'BEVEL')
        md.width = bevel
        md.segments = 3
    return o


def add_cyl(name, x, y, z, r, h, mat, segs=18, rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_cylinder_add(vertices=segs, radius=r, depth=h, location=(x, y, z), rotation=rot)
    o = bpy.context.active_object
    o.name = name
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    return o


def add_sphere(name, x, y, z, r, mat, segs=16):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=segs, ring_count=max(8, segs // 2), radius=r, location=(x, y, z))
    o = bpy.context.active_object
    o.name = name
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    return o


def add_light(name, kind, x, y, z, color, power, rot=(0, 0, 0), size=0.5, spot_size=None, blend=0.5):
    ld = bpy.data.lights.new(name, kind)
    ld.color = color
    ld.energy = power
    if kind == 'AREA':
        ld.size = size
    if kind == 'POINT':
        ld.shadow_soft_size = size
    if kind == 'SPOT' and spot_size is not None:
        ld.spot_size = spot_size
        ld.spot_blend = blend
    o = bpy.data.objects.new(name, ld)
    scene.collection.objects.link(o)
    o.location = (x, y, z)
    o.rotation_euler = rot
    return o


def make_image_mat(name, arr, estr=4.0):
    h, w, _ = arr.shape
    img = bpy.data.images.new(name + '_img', width=w, height=h)
    rgba = np.ones((h, w, 4), dtype=np.float32)
    rgba[:, :, :3] = arr[::-1, :, :]
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    m, nt, b = new_mat(name)
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.image = img
    nt.links.new(tex.outputs['Color'], b.inputs['Emission Color'])
    set_in(b, base=(0.02, 0.02, 0.02, 1.0), estr=estr, rough=0.3)
    return m


def poster_tex(kind):
    w, h = 80, 112
    a = np.zeros((h, w, 3), dtype=np.float32)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / (w - 1)
    v = yy / (h - 1)
    if kind == 0:
        a[:, :] = (0.22, 0.07, 0.06)
        head = ((u - 0.5) ** 2 / 0.03 + (v - 0.34) ** 2 / 0.05) < 1.0
        a[head] = (0.78, 0.30, 0.20)
        body = (v > 0.50) & (v < 0.86) & (np.abs(u - 0.5) < 0.28)
        a[body] = (0.10, 0.10, 0.13)
        title = (v > 0.06) & (v < 0.14) & (u > 0.15) & (u < 0.85)
        a[title] = (0.85, 0.72, 0.45)
    elif kind == 1:
        a[:, :] = (0.50, 0.44, 0.34)
        circ = ((u - 0.5) ** 2 + (v - 0.42) ** 2) < 0.045
        a[circ] = (0.78, 0.20, 0.16)
        band = (v > 0.72) & (v < 0.80) & (u > 0.12) & (u < 0.88)
        a[band] = (0.14, 0.16, 0.22)
        band2 = (v > 0.12) & (v < 0.2) & (u > 0.2) & (u < 0.8)
        a[band2] = (0.55, 0.16, 0.12)
    else:
        a[:, :] = (0.06, 0.12, 0.20)
        tri = (v > 0.35) & (np.abs(u - 0.5) < (v - 0.35) * 0.85)
        a[tri] = (0.68, 0.74, 0.80)
        band = (v > 0.82) & (v < 0.90) & (u > 0.15) & (u < 0.85)
        a[band] = (0.80, 0.62, 0.30)
    return a


world = bpy.data.worlds.new('W')
scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes['Background']
bg.inputs['Color'].default_value = (0.012, 0.016, 0.026, 1.0)
bg.inputs['Strength'].default_value = 0.45

# ---------------- materials ----------------
floor, nt, b = new_mat('floor')
set_in(b, base=(0.050, 0.058, 0.066, 1.0), rough=0.38, spec=0.7, coat=0.35, coat_rough=0.08)
tc = nt.nodes.new('ShaderNodeTexCoord')
brick = nt.nodes.new('ShaderNodeTexBrick')
brick.inputs['Scale'].default_value = 1.15
brick.inputs['Mortar Size'].default_value = 0.018
brick.inputs['Color1'].default_value = (0.058, 0.067, 0.076, 1)
brick.inputs['Color2'].default_value = (0.042, 0.049, 0.057, 1)
brick.inputs['Mortar'].default_value = (0.02, 0.022, 0.025, 1)
nt.links.new(tc.outputs['Object'], brick.inputs['Vector'])
nt.links.new(brick.outputs['Color'], b.inputs['Base Color'])
nz = nt.nodes.new('ShaderNodeTexNoise')
nz.inputs['Scale'].default_value = 0.7
nt.links.new(tc.outputs['Object'], nz.inputs['Vector'])
ramp = nt.nodes.new('ShaderNodeValToRGB')
ramp.color_ramp.elements[0].position = 0.42
ramp.color_ramp.elements[0].color = (0.27, 0.27, 0.27, 1)
ramp.color_ramp.elements[1].position = 0.62
ramp.color_ramp.elements[1].color = (0.62, 0.62, 0.62, 1)
nt.links.new(nz.outputs['Fac'], ramp.inputs['Fac'])
nt.links.new(ramp.outputs['Color'], b.inputs['Roughness'])

wall, nt, b = new_mat('wall')
set_in(b, base=(0.12, 0.125, 0.13, 1.0), rough=0.75, spec=0.35)
tc = nt.nodes.new('ShaderNodeTexCoord')
nz = nt.nodes.new('ShaderNodeTexNoise')
nz.inputs['Scale'].default_value = 1.6
nz.inputs['Detail'].default_value = 6.0
nt.links.new(tc.outputs['Object'], nz.inputs['Vector'])
ramp = nt.nodes.new('ShaderNodeValToRGB')
ramp.color_ramp.elements[0].position = 0.36
ramp.color_ramp.elements[0].color = (0.060, 0.064, 0.070, 1)
ramp.color_ramp.elements[1].position = 0.66
ramp.color_ramp.elements[1].color = (0.170, 0.175, 0.185, 1)
nt.links.new(nz.outputs['Fac'], ramp.inputs['Fac'])
nt.links.new(ramp.outputs['Color'], b.inputs['Base Color'])

wainscot = smat('wainscot', (0.05, 0.06, 0.07), rough=0.4, coat=0.3)
bench_m = smat('bench', (0.035, 0.05, 0.075), rough=0.35, coat=0.3)
metal_d = smat('metald', (0.03, 0.035, 0.04), rough=0.35, metal=0.8)
door_m = smat('door', (0.075, 0.085, 0.095), rough=0.45, metal=0.5)
neon = smat('neon', (0.2, 0.03, 0.02), rough=0.3, emit=(1.0, 0.06, 0.02), estr=5.0)
neon_or = smat('neon_or', (0.2, 0.1, 0.02), rough=0.3, emit=(1.0, 0.30, 0.06), estr=4.0)
lamp_cool = smat('lamp_cool', (0.1, 0.1, 0.1), rough=0.3, emit=(0.62, 0.76, 1.0), estr=4.5)
redlamp = smat('redlamp', (0.2, 0.04, 0.03), rough=0.3, emit=(1.0, 0.16, 0.08), estr=5.0)
debris_m = [smat('deb%d' % k, c, rough=0.6) for k, c in enumerate([(0.10, 0.10, 0.105), (0.07, 0.07, 0.075), (0.13, 0.11, 0.09)])]
paper_m = smat('paper', (0.42, 0.40, 0.36), rough=0.7)
post_a = make_image_mat('post_a', poster_tex(0), estr=0.55)
post_b = make_image_mat('post_b', poster_tex(1), estr=0.75)
post_c = make_image_mat('post_c', poster_tex(2), estr=0.65)

# ---------------- room ----------------
add_box('floor', 0, 0, -0.05, 40, 40, 0.1, floor)
WY = 6.0
add_box('wall_back', 0, WY + 0.25, 2.8, 40, 0.5, 5.6, wall)
add_box('wain_back', 0, WY - 0.03, 0.7, 40, 0.08, 1.4, wainscot)
add_box('wall_left', -8.6, 0, 2.8, 0.5, 16, 5.6, wall)
add_box('wain_left', -8.33, 1.0, 0.7, 0.08, 13, 1.4, wainscot)
add_box('wall_right', 9.2, WY - 2.0, 2.8, 0.5, 4.2, 5.6, wall)
add_box('pillar_r', 8.9, 1.4, 2.8, 0.6, 0.6, 5.6, wall)
# ceiling dark slab with a cool light strip
for cx in (-4.0, 1.5, 6.0):
    add_box('strip', cx, 1.2, 5.42, 2.2, 0.22, 0.06, lamp_cool)
    add_light('strip_l', 'AREA', cx, 1.2, 5.3, (0.60, 0.76, 1.0), 95.0, size=2.2)

# door on the back wall (left of centre)
add_box('door_frame', -3.4, WY - 0.06, 1.3, 1.55, 0.14, 2.6, metal_d)
add_box('door', -3.4, WY - 0.10, 1.22, 1.25, 0.10, 2.36, door_m, bevel=0.03)
add_box('door_win', -3.4, WY - 0.16, 1.72, 0.66, 0.04, 0.62, lamp_cool)
add_box('door_handle', -2.92, WY - 0.17, 1.15, 0.06, 0.08, 0.22, metal_d)
add_sphere('red_lamp', -3.4, WY - 0.30, 2.82, 0.13, redlamp)
add_light('red_lamp_l', 'POINT', -3.4, WY - 0.6, 2.8, (1.0, 0.25, 0.12), 95.0, size=0.2)

# posters
for (px, pz, mat, sx, sz) in [(-6.6, 2.05, post_b, 1.25, 1.75), (-5.1, 2.15, post_a, 1.15, 1.6), (-1.2, 2.0, post_c, 1.2, 1.7), (0.4, 2.1, post_a, 1.0, 1.4)]:
    add_box('poster_frame', px, WY - 0.05, pz, sx + 0.12, 0.06, sz + 0.12, metal_d)
    add_box('poster', px, WY - 0.085, pz, sx, 0.03, sz, mat)

# benches along the back wall (right half) and one on the left wall
for bx in (2.2, 4.4, 6.6):
    add_box('bench_seat', bx, WY - 0.55, 0.52, 1.9, 0.55, 0.10, bench_m, bevel=0.03)
    add_box('bench_back', bx, WY - 0.22, 0.92, 1.9, 0.10, 0.62, bench_m, rot=(-0.12, 0, 0), bevel=0.03)
    for lx in (-0.8, 0.8):
        add_box('bench_leg', bx + lx, WY - 0.55, 0.26, 0.08, 0.45, 0.52, metal_d)
add_box('bench2_seat', -7.55, -0.8, 0.52, 0.55, 2.1, 0.10, bench_m, bevel=0.03)
add_box('bench2_back', -7.22, -0.8, 0.92, 0.10, 2.1, 0.62, bench_m, rot=(0, 0.12, 0), bevel=0.03)
# trash bin + papers
add_cyl('bin', 1.15, 5.0, 0.45, 0.30, 0.9, metal_d, segs=16)
for _ in range(18):
    px = random.uniform(-2.0, 6.0)
    py = random.uniform(0.5, 5.2)
    add_box('paper', px, py, 0.015, random.uniform(0.18, 0.36), random.uniform(0.14, 0.28), 0.012, paper_m, rot_z=random.uniform(0, 3.14))

# broken floor tiles / debris heap (centre-right, like the reference)
for _ in range(46):
    px = random.gauss(3.6, 1.3)
    py = random.gauss(2.3, 1.1)
    if WY - 0.9 < py:
        continue
    s = random.uniform(0.16, 0.5)
    add_box('debris', px, py, random.uniform(0.03, 0.09), s, s * random.uniform(0.6, 1.0), random.uniform(0.06, 0.14), random.choice(debris_m),
            rot=(random.uniform(-0.25, 0.25), random.uniform(-0.25, 0.25), random.uniform(0, 3.14)), bevel=0.02)

# ---------------- red neon glyphs on the back wall and left wall ----------------
def glyph(cx, cy, cz, rot_z=0.0, s=1.0, mat=neon, mirror=1.0):
    """Abstract neon rune made of thin emissive bars on a wall plane (local X right, Z up)."""
    def bar(dx, dz, w, h, ang=0.0, dy_extra=0.0):
        ox = cx + (dx * mirror) * math.cos(rot_z) * s
        oy = cy + (dx * mirror) * math.sin(rot_z) * s + dy_extra
        add_box('glyph', ox, oy, cz + dz * s, w * s, 0.035, h * s, mat, rot=(0, ang, rot_z))
    bar(0.0, 0.0, 0.075, 1.0)
    bar(0.30, 0.25, 0.075, 0.52, 0.75)
    bar(0.30, -0.25, 0.075, 0.52, -0.75)
    bar(-0.02, 0.30, 0.50, 0.075, 0.15)
    bar(0.0, -0.42, 0.40, 0.075)


glyph(-7.3, WY - 0.12, 3.05, 0.0, 1.0)
glyph(-6.9, WY - 0.12, 1.55, 0.0, 0.72, neon_or)
glyph(-0.2, WY - 0.12, 3.1, 0.0, 0.95, neon, -1.0)
glyph(0.55, WY - 0.12, 2.65, 0.0, 0.75, neon)
glyph(8.0, WY - 0.12, 3.0, 0.0, 0.8, neon, -1.0)
# left wall glyphs (plane is Y/Z, facing +X): rot_z = +90 deg
glyph(-8.28, 2.6, 2.9, rot_z=math.pi / 2, s=0.95, mirror=-1.0)
glyph(-8.28, 0.4, 2.2, rot_z=math.pi / 2, s=0.75, mirror=-1.0, mat=neon_or)
# red spill lights from glyph clusters
add_light('neon_l1', 'POINT', -7.0, WY - 1.0, 2.8, (1.0, 0.10, 0.04), 80.0, size=0.3)
add_light('neon_l2', 'POINT', 0.2, WY - 1.0, 2.8, (1.0, 0.10, 0.04), 95.0, size=0.3)
add_light('neon_l3', 'POINT', -7.4, 1.8, 2.4, (1.0, 0.14, 0.06), 70.0, size=0.3)
add_light('neon_l4', 'POINT', 8.0, WY - 1.0, 2.7, (1.0, 0.10, 0.04), 55.0, size=0.3)
add_light('fill_room', 'AREA', 2.0, -3.0, 5.0, (0.28, 0.36, 0.55), 95.0, size=10.0)

# ---------------- camera ----------------
cam_data = bpy.data.cameras.new('Cam')
cam_data.type = 'ORTHO'
cam_data.ortho_scale = 19.5
cam = bpy.data.objects.new('Cam', cam_data)
scene.collection.objects.link(cam)
target = Vector((0.3, 2.6, 1.5))
az = math.radians(33.0)
el = math.radians(46.0)
D = 40.0
loc = target + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * D
cam.location = loc
cam.rotation_euler = (target - loc).to_track_quat('-Z', 'Y').to_euler()
cam_data.clip_start = 1.0
cam_data.clip_end = 200.0
scene.camera = cam

print('BLENDER_INTERIOR render', RX, RY, SPP, '->', OUT)
bpy.ops.render.render(write_still=True)
print('BLENDER_INTERIOR done')
