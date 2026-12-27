# -*- coding: utf-8 -*-
"""Blender (Cycles/OptiX) character sprites for hello_nightwatch (transparent RGBA).
Run: blender -b --python blender_chars.py -- <out_dir> [spp] [res]
Renders: hero_idle.png, hero_cast.png, ghoul_a.png, ghoul_b.png, ghoul_lunge.png, ghoul_dead.png, boss.png"""
import bpy, math, sys, os, random
from mathutils import Vector, Euler, Quaternion

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
OUT = argv[0] if argv else '.'
SPP = int(argv[1]) if len(argv) > 1 else 64
RES = int(argv[2]) if len(argv) > 2 else 512
os.makedirs(OUT, exist_ok=True)
random.seed(3)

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
scene.cycles.max_bounces = 4
scene.cycles.transparent_max_bounces = 8
scene.render.resolution_x = RES
scene.render.resolution_y = RES
scene.render.resolution_percentage = 100
scene.render.film_transparent = True
scene.render.image_settings.file_format = 'PNG'
scene.render.image_settings.color_mode = 'RGBA'
scene.view_settings.view_transform = 'AgX'
try:
    scene.view_settings.look = 'AgX - Medium High Contrast'
except Exception:
    pass
scene.view_settings.exposure = 0.55

world = bpy.data.worlds.new('W')
scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes['Background']
bg.inputs['Color'].default_value = (0.03, 0.05, 0.09, 1.0)
bg.inputs['Strength'].default_value = 0.45

# ------------------------------------------------------------------ helpers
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


def smat(name, base, rough=0.5, metal=0.0, emit=None, estr=0.0, coat=0.0, coat_rough=0.05, bump=0.0, bump_scale=25.0, bump_dist=0.01):
    m, nt, b = new_mat(name)
    set_in(b, base=(base[0], base[1], base[2], 1.0), rough=rough, metal=metal, coat=coat, coat_rough=coat_rough)
    if emit is not None:
        set_in(b, emit=(emit[0], emit[1], emit[2], 1.0), estr=estr)
    if bump > 0:
        tc = nt.nodes.new('ShaderNodeTexCoord')
        nz = nt.nodes.new('ShaderNodeTexNoise')
        nz.inputs['Scale'].default_value = bump_scale
        nz.inputs['Detail'].default_value = 4.0
        nt.links.new(tc.outputs['Object'], nz.inputs['Vector'])
        bp = nt.nodes.new('ShaderNodeBump')
        bp.inputs['Strength'].default_value = bump
        bp.inputs['Distance'].default_value = bump_dist
        nt.links.new(nz.outputs['Fac'], bp.inputs['Height'])
        nt.links.new(bp.outputs['Normal'], b.inputs['Normal'])
    return m


def sphere(name, loc, r, mat, scale=(1, 1, 1), rot=(0, 0, 0), segs=24):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=segs, ring_count=max(10, segs // 2), radius=r, location=loc, rotation=rot)
    o = bpy.context.active_object
    o.name = name
    o.scale = scale
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    return o


def box(name, loc, size, mat, rot=(0, 0, 0), bevel=0.0):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=loc, rotation=rot)
    o = bpy.context.active_object
    o.name = name
    o.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    o.data.materials.append(mat)
    if bevel > 0:
        md = o.modifiers.new('bev', 'BEVEL')
        md.width = bevel
        md.segments = 3
    return o


def bone(name, p0, p1, r0, r1, mat, segs=16):
    """Tapered capsule-like limb from p0 to p1 (cone along the segment + joint spheres at ends)."""
    p0 = Vector(p0)
    p1 = Vector(p1)
    d = p1 - p0
    ln = d.length
    mid = (p0 + p1) / 2
    bpy.ops.mesh.primitive_cone_add(vertices=segs, radius1=r0, radius2=r1, depth=ln, location=mid)
    o = bpy.context.active_object
    o.name = name
    o.rotation_euler = d.to_track_quat('Z', 'Y').to_euler()
    o.data.materials.append(mat)
    bpy.ops.object.shade_smooth()
    return o


def light(name, kind, loc, color, power, rot=(0, 0, 0), size=1.0, spot_size=None, blend=0.5):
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
    o.location = loc
    o.rotation_euler = rot
    return o


char_objs = []


def T(o):
    char_objs.append(o)
    return o


def clear_char():
    global char_objs
    for o in char_objs:
        try:
            bpy.data.objects.remove(o, do_unlink=True)
        except Exception:
            pass
    char_objs = []


def setup_camera(target, ortho_scale, az_deg=20.0, el_deg=30.0, dist=14.0):
    for o in list(bpy.data.objects):
        if o.type == 'CAMERA':
            bpy.data.objects.remove(o, do_unlink=True)
    cd = bpy.data.cameras.new('Cam')
    cd.type = 'ORTHO'
    cd.ortho_scale = ortho_scale
    cam = bpy.data.objects.new('Cam', cd)
    scene.collection.objects.link(cam)
    az = math.radians(az_deg)
    el = math.radians(el_deg)
    t = Vector(target)
    loc = t + Vector((math.sin(az) * math.cos(el), -math.cos(az) * math.cos(el), math.sin(el))) * dist
    cam.location = loc
    cam.rotation_euler = (t - loc).to_track_quat('-Z', 'Y').to_euler()
    cd.clip_start = 0.5
    cd.clip_end = 60.0
    scene.camera = cam


def render(path):
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    print('[chars] saved', path)


# ------------------------------------------------------------------ lights (kept for all sprites)
L_key = light('key', 'AREA', (-2.2, -3.4, 3.2), (0.55, 0.72, 1.0), 300.0, rot=(math.radians(55), 0, math.radians(-32)), size=2.4)
L_rim = light('rim', 'AREA', (2.2, 2.6, 2.6), (0.32, 0.60, 1.0), 820.0, rot=(math.radians(-50), 0, math.radians(140)), size=1.6)
L_fill = light('fill', 'AREA', (3.0, -2.6, 1.4), (1.0, 0.74, 0.50), 70.0, rot=(math.radians(70), 0, math.radians(48)), size=2.0)
L_foot = light('foot', 'POINT', (0.0, 0.1, 0.25), (0.30, 0.58, 1.0), 0.0, size=0.3)

# ------------------------------------------------------------------ materials
M_coat = smat('coat', (0.050, 0.058, 0.074), rough=0.42, coat=0.35, bump=0.25, bump_scale=40.0, bump_dist=0.004)
M_coat2 = smat('coat2', (0.030, 0.036, 0.048), rough=0.5, bump=0.2, bump_scale=35.0)
M_boot = smat('boot', (0.012, 0.013, 0.016), rough=0.35, coat=0.3)
M_skin = smat('skin', (0.50, 0.36, 0.28), rough=0.55)
M_hair = smat('hair', (0.030, 0.024, 0.022), rough=0.45, bump=0.3, bump_scale=60.0)
M_steel = smat('steel', (0.55, 0.60, 0.66), rough=0.22, metal=1.0)
M_blade = smat('blade_glow', (0.05, 0.1, 0.2), rough=0.3, emit=(0.35, 0.65, 1.0), estr=6.0)
M_belt = smat('belt', (0.02, 0.018, 0.016), rough=0.4)
M_gold = smat('gold', (0.55, 0.40, 0.14), rough=0.3, metal=0.9)

G_skin = smat('gskin', (0.19, 0.20, 0.225), rough=0.58, bump=0.45, bump_scale=22.0, bump_dist=0.02)
G_dark = smat('gdark', (0.115, 0.125, 0.145), rough=0.66, bump=0.4, bump_scale=18.0, bump_dist=0.015)
G_claw = smat('claw', (0.07, 0.07, 0.08), rough=0.3, coat=0.3)
G_eye = smat('geye', (0.6, 0.05, 0.03), rough=0.2, emit=(1.0, 0.12, 0.06), estr=90.0)
G_maw = smat('gmaw', (0.12, 0.03, 0.03), rough=0.5)

B_fur = smat('bfur', (0.17, 0.19, 0.22), rough=0.75, bump=0.6, bump_scale=14.0, bump_dist=0.03)
B_fur2 = smat('bfur2', (0.11, 0.12, 0.15), rough=0.8, bump=0.5, bump_scale=12.0, bump_dist=0.025)
B_eye = smat('beye', (0.6, 0.3, 0.05), rough=0.2, emit=(1.0, 0.55, 0.12), estr=18.0)

# ------------------------------------------------------------------ hero
def build_hero(cast=False):
    lean = 0.10 if cast else 0.02
    # boots
    T(box('boot_l', (-0.135, -0.04, 0.12), (0.17, 0.34, 0.24), M_boot, bevel=0.05))
    T(box('boot_r', (0.135, -0.04, 0.12), (0.17, 0.34, 0.24), M_boot, bevel=0.05))
    # legs (dark trousers, mostly hidden by the coat)
    T(bone('leg_l', (-0.135, 0.0, 0.24), (-0.13, 0.0, 0.95), 0.085, 0.10, M_coat2))
    T(bone('leg_r', (0.135, 0.0, 0.24), (0.13, 0.0, 0.95), 0.085, 0.10, M_coat2))
    # long coat skirt (flared cone with wavy noise on the hem via displace)
    bpy.ops.mesh.primitive_cone_add(vertices=40, radius1=0.44, radius2=0.26, depth=0.96, location=(0, 0.01, 0.98 + lean * 0.1))
    coat = bpy.context.active_object
    coat.name = 'coat_skirt'
    coat.rotation_euler = (lean, 0, 0)
    coat.data.materials.append(M_coat)
    bpy.ops.object.shade_smooth()
    sub = coat.modifiers.new('sub', 'SUBSURF')
    sub.levels = 1
    sub.render_levels = 1
    tex = bpy.data.textures.new('hem', 'CLOUDS')
    tex.noise_scale = 0.25
    md = coat.modifiers.new('disp', 'DISPLACE')
    md.texture = tex
    md.strength = 0.045
    md.mid_level = 0.5
    T(coat)
    bpy.ops.mesh.primitive_torus_add(major_radius=0.44, minor_radius=0.012, major_segments=48, minor_segments=8, location=(0, 0.01, 0.51 + lean * 0.1))
    hem = bpy.context.active_object
    hem.name = 'hem_glow'
    hem.scale = (1.0, 1.0, 6.0)
    hem.data.materials.append(smat('hem_glow', (0.05, 0.1, 0.2), rough=0.3, emit=(0.16, 0.42, 1.0), estr=1.3))
    T(hem)
    # torso (broad chest)
    T(bone('torso', (0.0, 0.0 + lean * 0.1, 1.40), (0.0, -0.01 + lean * 0.5, 1.84), 0.25, 0.31, M_coat))
    T(sphere('chest', (0.0, -0.08 + lean * 0.5, 1.74), 0.26, M_coat, scale=(1.22, 0.82, 0.80)))
    # shoulder mantle / pauldrons
    T(sphere('pauld_l', (-0.35, 0.0 + lean * 0.4, 1.80), 0.125, M_coat2, scale=(1.05, 1.0, 0.82)))
    T(sphere('pauld_r', (0.35, 0.0 + lean * 0.4, 1.80), 0.125, M_coat2, scale=(1.05, 1.0, 0.82)))
    # belt + buckle
    T(sphere('belt', (0.0, 0.0 + lean * 0.2, 1.42), 0.30, M_belt, scale=(1.0, 0.86, 0.16)))
    T(sphere('buckle', (0.0, -0.255, 1.42), 0.055, M_gold, scale=(1.0, 0.4, 0.9)))
    # collar
    bpy.ops.mesh.primitive_cone_add(vertices=28, radius1=0.17, radius2=0.12, depth=0.20, location=(0.0, 0.01, 1.97))
    col = bpy.context.active_object
    col.name = 'collar'
    col.data.materials.append(M_coat)
    bpy.ops.object.shade_smooth()
    T(col)
    # neck + head
    hy = -0.02 + lean * 0.55
    hz = 2.16
    T(bone('neck', (0.0, hy, 1.92), (0.0, hy - 0.01, 2.04), 0.075, 0.07, M_skin))
    T(sphere('head', (0.0, hy - 0.02, hz), 0.135, M_skin, scale=(0.92, 1.0, 1.10)))
    T(sphere('jaw', (0.0, hy - 0.085, hz - 0.06), 0.075, smat('stubble', (0.20, 0.155, 0.13), rough=0.6), scale=(1.0, 0.9, 0.75)))
    T(sphere('hair', (0.0, hy + 0.022, hz + 0.045), 0.142, M_hair, scale=(0.96, 0.98, 0.86)))
    T(sphere('hair_back', (0.0, hy + 0.07, hz + 0.01), 0.115, M_hair, scale=(0.95, 0.8, 0.95)))
    # left arm (hangs, slightly bent)
    sl = (-0.38, 0.0 + lean * 0.4, 1.78)
    el = (-0.47, -0.05, 1.36)
    hl = (-0.42, -0.17, 1.02)
    T(bone('arm_l_u', sl, el, 0.095, 0.08, M_coat))
    T(bone('arm_l_f', el, hl, 0.08, 0.065, M_coat))
    T(sphere('hand_l', hl, 0.07, M_boot, scale=(0.95, 1.0, 1.1)))
    # right arm + blade
    sr = (0.38, 0.0 + lean * 0.4, 1.78)
    if not cast:
        er = (0.50, -0.04, 1.38)
        hr = (0.50, -0.20, 1.04)
        blade_p0 = Vector((0.58, -0.24, 1.04))
        blade_p1 = Vector((1.02, -0.62, 0.42))
        blade_spin = 0.0
    else:
        er = (0.62, -0.16, 1.86)
        hr = (0.56, -0.42, 2.22)
        blade_p0 = Vector((0.57, -0.47, 2.26))
        blade_p1 = Vector((0.68, -0.62, 3.22))
        blade_spin = math.radians(15)
    T(bone('arm_r_u', sr, er, 0.095, 0.08, M_coat))
    T(bone('arm_r_f', er, hr, 0.08, 0.065, M_coat))
    T(sphere('hand_r', hr, 0.07, M_boot, scale=(0.95, 1.0, 1.1)))
    T(bone('blade', blade_p0, blade_p1, 0.045, 0.012, M_steel))
    # glowing fuller strip on the blade
    mid = (blade_p0 + blade_p1) / 2
    d = (blade_p1 - blade_p0)
    g = box('blade_glow', mid + Vector((0, -0.028, 0)), (0.022, 0.02, d.length * 0.82), M_blade, rot=(math.radians(-8), 0, 0))
    g.rotation_euler = d.to_track_quat('Z', 'Y').to_euler()
    g.location = mid + Vector((0, -0.03, 0))
    T(g)
    # guard + pommel
    T(sphere('guard', blade_p0, 0.055, M_gold, scale=(1.8 if not cast else 0.6, 1.2, 0.35), rot=(0, 0, 0)))


def do_hero():
    clear_char()
    L_foot.data.energy = 55.0
    setup_camera((0.16, -0.08, 1.18), 2.65)
    build_hero(False)
    render(os.path.join(OUT, 'hero_idle.png'))
    clear_char()
    L_foot.data.energy = 110.0
    build_hero(True)
    setup_camera((0.18, -0.12, 1.46), 3.35)
    render(os.path.join(OUT, 'hero_cast.png'))


# ------------------------------------------------------------------ ghoul
def build_ghoul(pose='a'):
    # pose: a / b / lunge / dead
    if pose == 'dead':
        # flat heap on the ground: body along X, head to the left, limbs splayed
        T(sphere('body', (0.10, 0.0, 0.20), 0.42, G_skin, scale=(1.55, 0.85, 0.46), rot=(0.0, 0.12, 0.25)))
        T(sphere('hip_mass', (0.52, 0.10, 0.16), 0.26, G_dark, scale=(1.1, 0.95, 0.55)))
        T(sphere('head', (-0.58, -0.14, 0.19), 0.165, G_skin, scale=(1.05, 1.1, 0.9), rot=(0.2, 0.5, 0.2)))
        T(sphere('jaw', (-0.63, -0.24, 0.13), 0.09, G_dark, scale=(1.0, 1.1, 0.6)))
        T(sphere('eye_l', (-0.665, -0.245, 0.205), 0.026, G_eye))
        T(sphere('eye_r', (-0.545, -0.25, 0.225), 0.026, G_eye))
        T(bone('arm_a', (-0.08, -0.22, 0.22), (0.42, -0.62, 0.07), 0.065, 0.05, G_skin))
        T(bone('arm_a2', (0.42, -0.62, 0.07), (0.86, -0.86, 0.05), 0.05, 0.04, G_dark))
        T(bone('arm_b', (0.02, 0.24, 0.24), (0.36, 0.62, 0.07), 0.065, 0.05, G_dark))
        T(bone('leg_a', (-0.24, 0.10, 0.20), (-0.82, 0.34, 0.08), 0.085, 0.06, G_dark))
        T(bone('leg_b', (-0.32, -0.04, 0.18), (-0.92, -0.16, 0.07), 0.085, 0.06, G_skin))
        for k, ang in enumerate((-0.5, 0.0, 0.5)):
            T(bone('claw%d' % k, (0.86, -0.86, 0.05), (1.06 + 0.05 * math.cos(ang), -1.02 + 0.12 * math.sin(ang), 0.03), 0.022, 0.005, G_claw))
        return
    lunge = pose == 'lunge'
    fwd = -0.42 if lunge else 0.0          # body pushed toward camera (-Y)
    lean = 0.75 if lunge else 0.32
    crouch = -0.12 if lunge else 0.0
    # pelvis & torso (hunched)
    pelvis = Vector((0.0 + (0.08 if lunge else 0.0), 0.05 + fwd * 0.4, 0.92 + crouch))
    chest = Vector((0.0 + (0.14 if lunge else 0.0), -0.10 + fwd * 0.75, 1.36 + crouch - lean * 0.22))
    T(bone('spine', pelvis, chest, 0.20, 0.27, G_skin))
    T(sphere('hump', chest + Vector((0.0, 0.10, 0.08 - lean * 0.05)), 0.19, G_dark, scale=(1.25, 0.9, 0.8)))
    T(sphere('belly', pelvis + Vector((0.0, -0.07, 0.06)), 0.19, G_skin, scale=(1.0, 0.95, 0.95)))
    # head (low, forward)
    head = chest + Vector((0.0, -0.42 - (0.10 if lunge else 0.0), 0.02 - lean * 0.10))
    T(bone('neck', chest + Vector((0.0, -0.12, 0.06)), head + Vector((0.0, 0.12, 0.0)), 0.11, 0.10, G_dark))
    T(sphere('head', head, 0.165, G_skin, scale=(0.92, 1.08, 0.98)))
    T(sphere('jaw', head + Vector((0.0, -0.085, -0.095)), 0.095, (G_maw if lunge else G_dark), scale=(1.05, 1.15, 0.62)))
    T(sphere('brow', head + Vector((0.0, -0.068, 0.07)), 0.12, G_dark, scale=(1.05, 0.75, 0.40)))
    T(sphere('eye_l', head + Vector((-0.062, -0.150, 0.022)), 0.032, G_eye))
    T(sphere('eye_r', head + Vector((0.062, -0.150, 0.022)), 0.032, G_eye))
    # ears / spikes
    T(bone('ear_l', head + Vector((-0.12, 0.02, 0.10)), head + Vector((-0.20, 0.06, 0.25)), 0.038, 0.006, G_dark))
    T(bone('ear_r', head + Vector((0.12, 0.02, 0.10)), head + Vector((0.20, 0.06, 0.25)), 0.038, 0.006, G_dark))
    # arms: long, forward, claws
    for side, sgn in (('l', -1.0), ('r', 1.0)):
        sh = chest + Vector((sgn * 0.36, -0.06, 0.02))
        if lunge:
            el = sh + Vector((sgn * 0.16, -0.42, -0.06))
            hd = el + Vector((sgn * 0.06, -0.50, -0.14))
        else:
            swing = 0.10 if (pose == 'a') == (sgn > 0) else -0.10
            el = sh + Vector((sgn * 0.14, -0.12 + swing, -0.46))
            hd = el + Vector((sgn * 0.04, -0.30 + swing * 1.6, -0.44))
        T(bone('arm_%s_u' % side, sh, el, 0.085, 0.07, G_skin))
        T(bone('arm_%s_f' % side, el, hd, 0.07, 0.055, G_dark))
        T(sphere('hand_%s' % side, hd, 0.075, G_dark, scale=(1.0, 1.15, 0.8)))
        for k, dx in enumerate((-0.045, 0.0, 0.045)):
            tip = hd + Vector((sgn * 0.03 + dx, -0.17 - (0.05 if lunge else 0.0), -0.07 if not lunge else -0.03))
            T(bone('claw_%s%d' % (side, k), hd + Vector((dx * 0.5, -0.03, -0.02)), tip, 0.024, 0.005, G_claw))
    # legs (bent); pose a: left leg forward, pose b: right leg forward
    for side, sgn in (('l', -1.0), ('r', 1.0)):
        hip = pelvis + Vector((sgn * 0.17, 0.0, -0.04))
        if lunge:
            if sgn < 0:
                knee = hip + Vector((-0.08, -0.34, -0.20))
                foot = Vector((hip.x - 0.10, hip.y - 0.42, 0.10))
            else:
                knee = hip + Vector((0.10, 0.24, -0.30))
                foot = Vector((hip.x + 0.14, hip.y + 0.62, 0.10))
        else:
            f = 1.0 if (pose == 'a') == (sgn < 0) else -1.0
            knee = hip + Vector((sgn * 0.03, -0.24 * f, -0.26))
            foot = Vector((hip.x + sgn * 0.04, hip.y - 0.10 * f, 0.10))
        T(bone('leg_%s_u' % side, hip, knee, 0.105, 0.08, G_skin))
        T(bone('leg_%s_f' % side, knee, foot + Vector((0, 0, 0.06)), 0.08, 0.06, G_dark))
        T(sphere('foot_%s' % side, foot, 0.085, G_dark, scale=(0.95, 1.7, 0.62)))


def do_ghoul(pose):
    clear_char()
    L_foot.data.energy = 0.0
    setup_camera((0.0, -0.16, 0.92 if pose != 'dead' else 0.34), 2.25 if pose != 'dead' else 2.7)
    build_ghoul(pose)
    render(os.path.join(OUT, 'ghoul_%s.png' % pose))


# ------------------------------------------------------------------ boss (werewolf-like beast)
def build_boss():
    # massive hunched torso
    pelvis = Vector((0.0, 0.10, 1.15))
    chest = Vector((0.0, -0.10, 2.10))
    T(bone('spine', pelvis, chest, 0.52, 0.80, B_fur))
    T(sphere('hump', chest + Vector((0.0, 0.38, 0.42)), 0.78, B_fur2, scale=(1.0, 0.95, 0.86)))
    T(sphere('chest_front', chest + Vector((0.0, -0.30, 0.05)), 0.60, B_fur, scale=(0.95, 0.75, 0.95)))
    T(sphere('neck_ruff', chest + Vector((0.0, -0.05, 0.62)), 0.55, B_fur2, scale=(1.05, 0.95, 0.72)))
    # head: wolf skull + snout + jaw
    head = chest + Vector((0.0, -0.52, 0.78))
    T(sphere('head', head, 0.36, B_fur, scale=(0.95, 1.05, 0.95)))
    T(bone('snout', head + Vector((0.0, -0.18, -0.06)), head + Vector((0.0, -0.62, -0.14)), 0.22, 0.11, B_fur))
    T(sphere('nose', head + Vector((0.0, -0.64, -0.10)), 0.075, G_claw, scale=(1.0, 0.8, 0.8)))
    T(bone('jaw', head + Vector((0.0, -0.12, -0.22)), head + Vector((0.0, -0.56, -0.34)), 0.17, 0.085, B_fur2))
    T(sphere('maw', head + Vector((0.0, -0.44, -0.22)), 0.11, G_maw, scale=(0.8, 1.2, 0.6)))
    for sgn in (-1.0, 1.0):
        T(sphere('eye', head + Vector((sgn * 0.15, -0.30, 0.10)), 0.05, B_eye))
        T(bone('ear', head + Vector((sgn * 0.22, 0.05, 0.22)), head + Vector((sgn * 0.30, 0.10, 0.58)), 0.09, 0.02, B_fur2))
        T(bone('fangs', head + Vector((sgn * 0.09, -0.46, -0.20)), head + Vector((sgn * 0.10, -0.48, -0.42 if sgn > 0 else -0.36)), 0.032, 0.008, G_claw))
        # huge arms with claws
        sh = chest + Vector((sgn * 0.78, -0.05, 0.25))
        el = sh + Vector((sgn * 0.30, -0.28, -0.82))
        hd = el + Vector((sgn * -0.10, -0.52, -0.70))
        T(bone('arm_u', sh, el, 0.30, 0.22, B_fur))
        T(bone('arm_f', el, hd, 0.22, 0.17, B_fur2))
        T(sphere('palm', hd, 0.21, B_fur2, scale=(1.0, 1.2, 0.8)))
        for k in range(4):
            dx = (k - 1.5) * 0.085
            T(bone('bclaw%d' % k, hd + Vector((dx, -0.08, -0.05)), hd + Vector((dx * 1.25, -0.28, -0.36)), 0.05, 0.012, G_claw))
        # legs (digitigrade-ish)
        hip = pelvis + Vector((sgn * 0.42, 0.0, -0.05))
        knee = hip + Vector((sgn * 0.10, -0.40, -0.42))
        ankle = knee + Vector((sgn * 0.02, 0.34, -0.42))
        foot = Vector((knee.x, ankle.y - 0.34, 0.10))
        T(bone('bleg_u', hip, knee, 0.32, 0.22, B_fur))
        T(bone('bleg_f', knee, ankle, 0.20, 0.15, B_fur2))
        T(bone('bleg_p', ankle, foot, 0.15, 0.13, B_fur))
        T(sphere('bfoot', foot, 0.20, B_fur2, scale=(1.0, 1.6, 0.55)))


def do_boss():
    clear_char()
    L_foot.data.energy = 0.0
    setup_camera((0.0, -0.25, 1.5), 4.3)
    build_boss()
    render(os.path.join(OUT, 'boss.png'))


do_hero()
do_ghoul('a')
do_ghoul('b')
do_ghoul('lunge')
do_ghoul('dead')
do_boss()
print('[chars] all done')
