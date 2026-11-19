"""Glasteile für das Kaleidoskop in Blender modellieren und mit Eevee rendern.

Aufruf (ein Worker):
    blender -b --factory-startup --python render_pieces.py -- --out teile --worker 0 --workers 2
    blender -b --factory-startup --python render_pieces.py -- --out probe --only 0,12,24,40,60,100

Je Teil entstehen in <out>/pNNN/:
    light.exr   Teil vor weißer Mattscheibe: durchgelassenes Licht (farblos bis auf Thin Film)
    refr.exr    Mattscheibe mit Koordinaten-Verlauf (R = x, G = y, B = 1): wohin das Glas den Blick lenkt
    mask.exr    Deckung im Alphakanal
    normal.exr  Neigung der obersten Oberfläche (für Glanzlichter in der App)
    thick.exr   Dicke des Glases entlang der Blickrichtung (per Strahlverfolgung gemessen)
    meta.json   Art, Brechzahl, Umriss für die Kollision
    preview.png farbige Vorschau
Koordinaten: das Bild deckt [-1, 1]² ab, wie die Material-Karten der App.
"""

import bpy
import bmesh
import json
import math
import os
import sys
import time

import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

RES = 512
GLINT_ANGLES = 8
GAP = 0.02  # Abstand der Teile zur Mattscheibe

# ---------- Teile-Katalog ----------

KINDS = [
    ("fluted", 10),
    ("tube", 10),
    ("sequin", 10),
    ("softdisc", 8),
    ("crystal", 12),
    ("dichroic", 12),
    ("cabochon", 8),
    ("cane", 10),
    ("rocaille", 8),
    ("shard", 12),
    ("drop", 10),
]


def catalog():
    out = []
    for kind, n in KINDS:
        for v in range(n):
            out.append((kind, v))
    return out


class Rng:
    def __init__(self, seed):
        self.r = np.random.default_rng(seed)

    def f(self, a=0.0, b=1.0):
        return float(self.r.uniform(a, b))

    def pick(self, seq):
        return seq[int(self.r.integers(len(seq)))]


def hash01(ix, iy, seed):
    x = (ix * 73856093) ^ (iy * 19349663) ^ (seed * 83492791)
    x = (x ^ (x >> 13)) * 1274126177
    return ((x ^ (x >> 16)) & 0xFFFF) / 65535.0


def value_noise(x, y, seed, freq):
    fx, fy = x * freq + 17.0, y * freq + 17.0
    ix, iy = np.floor(fx).astype(np.int64), np.floor(fy).astype(np.int64)
    tx, ty = fx - ix, fy - iy
    s = lambda t: t * t * (3 - 2 * t)
    a = hash01(ix, iy, seed) + (hash01(ix + 1, iy, seed) - hash01(ix, iy, seed)) * s(tx)
    b = hash01(ix, iy + 1, seed) + (hash01(ix + 1, iy + 1, seed) - hash01(ix, iy + 1, seed)) * s(tx)
    return a + (b - a) * s(ty)


def irregular_polygon(rng, n, rmin, rmax):
    pts = []
    for i in range(n):
        a = (i + rng.f(-0.3, 0.3)) / n * math.tau
        r = rng.f(rmin, rmax)
        pts.append((math.cos(a) * r, math.sin(a) * r))
    return pts


# ---------- Geometrie-Helfer ----------

def link(obj):
    bpy.context.scene.collection.objects.link(obj)
    return obj


def bake(obj):
    """Modifikatoren anwenden, ohne Operatoren (läuft auch ohne Fenster)"""
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(obj.evaluated_get(dg))
    if obj.type == "MESH":
        old = obj.data
        obj.modifiers.clear()
        obj.data = me
        bpy.data.meshes.remove(old)
        return obj
    new = link(bpy.data.objects.new(obj.name + "_m", me))
    new.matrix_world = obj.matrix_world
    bpy.data.objects.remove(obj)
    return new


def smooth(obj):
    me = obj.data
    me.polygons.foreach_set("use_smooth", np.ones(len(me.polygons), dtype=bool))
    me.update()


def get_co(obj):
    me = obj.data
    co = np.empty(len(me.vertices) * 3, dtype=np.float32)
    me.vertices.foreach_get("co", co)
    return co.reshape(-1, 3)


def set_co(obj, co):
    obj.data.vertices.foreach_set("co", co.astype(np.float32).ravel())
    obj.data.update()


def outline_solid(name, outlines, thick, bevel, voxel):
    """Flaches Glasteil aus Umriss (mehrere Umrisse = Löcher), mit gerundeten Kanten"""
    cu = bpy.data.curves.new(name, "CURVE")
    cu.dimensions = "2D"
    cu.fill_mode = "BOTH"
    cu.extrude = max(thick / 2 - bevel, 0.001)
    cu.bevel_depth = bevel
    cu.bevel_resolution = 4
    for pts in outlines:
        sp = cu.splines.new("POLY")
        sp.points.add(len(pts) - 1)
        for i, (x, y) in enumerate(pts):
            sp.points[i].co = (x, y, 0.0, 1.0)
        sp.use_cyclic_u = True
    obj = bake(link(bpy.data.objects.new(name, cu)))
    m = obj.modifiers.new("remesh", "REMESH")
    m.mode = "VOXEL"
    m.voxel_size = voxel
    m.adaptivity = 0.0
    obj = bake(obj)
    smooth(obj)
    return obj


def top_mask(co, thick):
    # weicher Übergang: nur die Oberseite wird verformt, die Kante bleibt rund
    return np.clip((co[:, 2] + thick * 0.15) / (thick * 0.5), 0.0, 1.0)


def apply_transform(obj):
    co = get_co(obj)
    m = np.array(obj.matrix_world, dtype=np.float64)
    co = co @ m[:3, :3].T + m[:3, 3]
    set_co(obj, co)
    obj.matrix_world.identity()


def rest_on_diffuser(obj):
    co = get_co(obj)
    co[:, 2] -= co[:, 2].min()
    set_co(obj, co)
    obj.location.z = GAP


def star(n, outer, inner, rot, steps=6):
    pts = []
    for i in range(2 * n):
        a0 = rot + i / (2 * n) * math.tau
        r = outer if i % 2 == 0 else outer * inner
        pts.append((math.cos(a0) * r, math.sin(a0) * r))
    return pts


def circle(r, n=48, cx=0.0, cy=0.0):
    return [(cx + math.cos(i / n * math.tau) * r, cy + math.sin(i / n * math.tau) * r) for i in range(n)]


# ---------- Formen ----------

def build(kind, v, rng):
    """Gibt (Glasobjekt, Zusatzobjekte, Metadaten) zurück"""
    extra = []
    meta = {"kind": kind, "variant": v, "ior": 1.52, "rough": 0.0, "film": 0.0, "film_ior": 1.5}

    if kind == "fluted":
        n = rng.pick([3, 4, 4, 5, 6])
        pts = irregular_polygon(rng, n, 0.78, 0.95)
        t = 0.16
        obj = outline_solid("glas", [pts], t, 0.05, 0.01)
        co = get_co(obj)
        period, phi = rng.f(0.1, 0.2), rng.f(0, math.pi)
        ridge = 0.5 + 0.5 * np.cos(math.tau * (co[:, 0] * math.cos(phi) + co[:, 1] * math.sin(phi)) / period)
        co[:, 2] += top_mask(co, t) * ridge * 0.045
        set_co(obj, co)
        meta.update(ior=1.49, hull=pts)

    elif kind == "dichroic":
        n = rng.pick([4, 5, 5, 6])
        pts = irregular_polygon(rng, n, 0.6, 0.95)
        t = rng.f(0.12, 0.17)
        obj = outline_solid("glas", [pts], t, 0.035, 0.01)
        co = get_co(obj)
        tm = top_mask(co, t)
        z = co[:, 2].copy()
        for _ in range(2):
            a, b = rng.f(-0.12, 0.12), rng.f(-0.12, 0.12)
            plane = t * 0.4 + a * co[:, 0] + b * co[:, 1]
            z = np.where(tm > 0.5, np.minimum(z, plane), z)
        co[:, 2] = z
        set_co(obj, co)
        meta.update(film=rng.f(550, 900), film_ior=rng.f(1.8, 2.3), rough=0.05, hull=pts)

    elif kind == "shard":
        # Bruchglas: scharfkantig, keilförmig, mit Muschelbruch an einer Ecke
        n = rng.pick([3, 4, 4, 5])
        pts = irregular_polygon(rng, n, 0.55, 0.97)
        t = rng.f(0.12, 0.2)
        obj = outline_solid("glas", [pts], t, 0.012, 0.009)
        co = get_co(obj)
        wa, wb = rng.f(-0.35, 0.35), rng.f(-0.35, 0.35)
        co[:, 2] *= 1.0 + wa * co[:, 0] + wb * co[:, 1]
        cx, cy = pts[int(rng.f(0, n - 0.01))]
        d = np.hypot(co[:, 0] - cx, co[:, 1] - cy)
        co[:, 2] += top_mask(co, t) * 0.018 * np.sin(d * 34.0) * np.exp(-2.5 * d)
        set_co(obj, co)
        meta.update(ior=1.52, rough=0.035, hull=pts)

    elif kind == "sequin":
        # Stern-Paillette: dünn, gewölbt, mit Loch und Prägung
        n = rng.pick([5, 6, 6, 8])
        rot = rng.f(0, math.tau)
        outer = star(n, 0.95, rng.f(0.48, 0.62), rot)
        hole = circle(0.1, 24)
        t = 0.04
        obj = outline_solid("glas", [outer, hole], t, 0.014, 0.006)
        co = get_co(obj)
        r = np.hypot(co[:, 0], co[:, 1])
        ang = np.arctan2(co[:, 1], co[:, 0]) - rot
        co[:, 2] += 0.12 * (1 - np.clip(r, 0, 1) ** 2)
        co[:, 2] += top_mask(co, t) * 0.014 * np.abs(np.sin(ang * n))
        set_co(obj, co)
        meta.update(ior=1.5, film=rng.f(300, 520), film_ior=rng.f(1.4, 1.7), hull=outer[0::2])

    elif kind == "softdisc":
        bpy.ops.mesh.primitive_cylinder_add(vertices=96, radius=0.92, depth=0.26)
        obj = bpy.context.active_object
        m = obj.modifiers.new("bev", "BEVEL")
        m.width, m.segments = 0.11, 6
        obj = bake(obj)
        co = get_co(obj)
        co[:, 2] *= 1.0 + 0.25 * (value_noise(co[:, 0], co[:, 1], v + 5, 2.2) - 0.5)
        set_co(obj, co)
        smooth(obj)
        meta.update(ior=1.5, rough=0.38, hull=circle(0.92, 16))

    elif kind == "crystal":
        # Geschliffener Kristall: Tafel, Krone (etwa 37°), Rundiste und Pavillon
        k = rng.pick([6, 8, 8, 10, 12])
        a0 = rng.f(0, math.tau)
        h = rng.f(0.5, 0.65)
        rings = [(0.5, h, 0.0), (0.9, h * 0.45, 0.5), (0.9, h * 0.38, 0.5), (0.14, 0.0, 0.0)]
        bm = bmesh.new()
        for r, z, twist in rings:
            for i in range(k):
                a = a0 + (i + twist) / k * math.tau
                bm.verts.new((math.cos(a) * r, math.sin(a) * r, z))
        bmesh.ops.convex_hull(bm, input=bm.verts)
        me = bpy.data.meshes.new("glas")
        bm.to_mesh(me)
        bm.free()
        obj = link(bpy.data.objects.new("glas", me))
        meta.update(ior=1.62, rough=0.05, hull=[(math.cos(a0 + (i + 0.5) / k * math.tau) * 0.9, math.sin(a0 + (i + 0.5) / k * math.tau) * 0.9) for i in range(k)])

    elif kind == "cabochon":
        bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=0.92)
        obj = bpy.context.active_object
        co = get_co(obj)
        co[:, 2] *= rng.f(0.3, 0.45)
        set_co(obj, co)
        smooth(obj)
        meta.update(ior=1.55, hull=circle(0.92, 16))

    elif kind == "drop":
        bpy.ops.mesh.primitive_uv_sphere_add(segments=64, ring_count=32, radius=0.9)
        obj = bpy.context.active_object
        co = get_co(obj)
        f = 1.0 - 0.62 * ((co[:, 0] + 0.9) / 1.8) ** 1.6
        co[:, 1] *= 0.62 * f
        co[:, 2] *= 0.4 * f
        set_co(obj, co)
        smooth(obj)
        obj.rotation_euler.z = rng.f(0, math.tau)
        obj = bake(obj)
        c2 = get_co(obj)
        meta.update(ior=1.52, hull=[(float(x), float(y)) for x, y in c2[::max(1, len(c2) // 64), :2]])

    elif kind == "rocaille":
        bpy.ops.mesh.primitive_torus_add(major_radius=0.62, minor_radius=0.32, major_segments=64, minor_segments=24)
        obj = bpy.context.active_object
        co = get_co(obj)
        co[:, 2] *= 0.85
        set_co(obj, co)
        smooth(obj)
        meta.update(ior=1.52, hull=circle(0.94, 16))

    elif kind == "tube":
        w = rng.f(0.18, 0.26)
        bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=w, depth=1.9, end_fill_type="NOTHING", rotation=(0, math.pi / 2, 0))
        obj = bpy.context.active_object
        m = obj.modifiers.new("wand", "SOLIDIFY")
        m.thickness, m.offset, m.use_rim = w * 0.38, -1.0, True
        m2 = obj.modifiers.new("bev", "BEVEL")
        m2.width, m2.segments, m2.limit_method = w * 0.12, 3, "ANGLE"
        obj = bake(obj)
        smooth(obj)
        meta.update(ior=1.52, hull=[(-0.95, -w), (0.95, -w), (0.95, w), (-0.95, w)], half_h=w + 0.04)

    elif kind == "cane":
        w = rng.f(0.12, 0.17)
        bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=w, depth=1.9, rotation=(0, math.pi / 2, 0))
        obj = bpy.context.active_object
        m = obj.modifiers.new("bev", "BEVEL")
        m.width, m.segments, m.limit_method = w * 0.45, 5, "ANGLE"
        obj = bake(obj)
        smooth(obj)
        # Eingedrehte milchweiße Fäden
        freq = rng.f(5.0, 9.0)
        nthreads = rng.pick([1, 2, 2, 3])
        for k in range(nthreads):
            cu = bpy.data.curves.new("faden", "CURVE")
            cu.dimensions = "3D"
            cu.bevel_depth = w * 0.09
            cu.bevel_resolution = 3
            sp = cu.splines.new("POLY")
            npts = 300
            sp.points.add(npts - 1)
            for i in range(npts):
                x = -0.85 + 1.7 * i / (npts - 1)
                a = x * freq * math.pi + k * math.tau / nthreads
                sp.points[i].co = (x, math.cos(a) * w * 0.55, math.sin(a) * w * 0.55, 1.0)
            extra.append(link(bpy.data.objects.new("faden", cu)))
        meta.update(ior=1.52, hull=[(-0.95, -w), (0.95, -w), (0.95, w), (-0.95, w)], half_h=w + 0.04, threads=True)

    else:
        raise ValueError(kind)

    apply_transform(obj)
    rest_on_diffuser(obj)
    axis_z = max(c[2] for c in obj.bound_box) / 2
    apply_transform(obj)
    for e in extra:
        e.location.z = GAP + axis_z
    return obj, extra, meta


# ---------- Szene ----------

def sock(sockets, ident):
    return next(x for x in sockets if x.identifier == ident)


def node(tree, kind, **kw):
    n = tree.nodes.new(kind)
    for k, val in kw.items():
        setattr(n, k, val)
    return n


def setup_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.engine = "BLENDER_EEVEE"
    e = s.eevee
    e.taa_render_samples = 32
    e.use_raytracing = True
    e.ray_tracing_method = "SCREEN"
    o = e.ray_tracing_options
    for attr, val in [("resolution_scale", "1"), ("trace_max_roughness", 0.5), ("use_denoise", True)]:
        if hasattr(o, attr):
            setattr(o, attr, val)
    e.use_fast_gi = False
    e.use_overscan = True
    e.overscan_size = 0.05
    e.use_shadows = True
    s.render.filter_size = 1.0
    s.render.resolution_x = s.render.resolution_y = RES
    s.render.resolution_percentage = 100
    s.view_settings.view_transform = "Standard"
    s.view_settings.look = "None"
    s.view_settings.exposure = 0.0
    s.view_settings.gamma = 1.0
    s.render.image_settings.file_format = "OPEN_EXR"
    s.render.image_settings.exr_codec = "ZIP"

    # Raumlicht für die Glanzlichter: viele verteilte helle Flecken, drehbar
    world = bpy.data.worlds.new("raum")
    world.use_nodes = True
    wt = world.node_tree
    bg = wt.nodes["Background"]
    tc = node(wt, "ShaderNodeTexCoord")
    mp = node(wt, "ShaderNodeMapping")
    vo = node(wt, "ShaderNodeTexVoronoi")
    vo.inputs["Scale"].default_value = 5.0
    rp = node(wt, "ShaderNodeMapRange")
    rp.inputs["From Min"].default_value = 0.0
    rp.inputs["From Max"].default_value = 0.22
    rp.inputs["To Min"].default_value = 1.0
    rp.inputs["To Max"].default_value = 0.0
    sp = node(wt, "ShaderNodeSeparateXYZ")
    up = node(wt, "ShaderNodeMath", operation="GREATER_THAN")
    up.inputs[1].default_value = 0.05
    mul = node(wt, "ShaderNodeMath", operation="MULTIPLY")
    gain = node(wt, "ShaderNodeMath", operation="MULTIPLY")
    gain.inputs[1].default_value = 0.0
    wt.links.new(tc.outputs["Generated"], mp.inputs["Vector"])
    wt.links.new(mp.outputs[0], vo.inputs["Vector"])
    wt.links.new(vo.outputs["Distance"], rp.inputs["Value"])
    wt.links.new(tc.outputs["Generated"], sp.inputs[0])
    wt.links.new(sp.outputs["Z"], up.inputs[0])
    wt.links.new(rp.outputs[0], mul.inputs[0])
    wt.links.new(up.outputs[0], mul.inputs[1])
    wt.links.new(mul.outputs[0], gain.inputs[0])
    wt.links.new(gain.outputs[0], bg.inputs["Strength"])
    world.probe_resolution = "2048"
    world.sun_threshold = 1e6  # Lichtflecken nicht zu einer Sonne zusammenfassen
    s.world = world
    world["gain"] = gain.name
    world["map"] = mp.name

    cam = bpy.data.cameras.new("kamera")
    cam.type = "ORTHO"
    cam.ortho_scale = 2.0
    cam.clip_start, cam.clip_end = 0.1, 50.0
    co = link(bpy.data.objects.new("kamera", cam))
    co.location = (0, 0, 10)
    s.camera = co

    # Mattscheibe: leuchtende Fläche unter den Teilen
    bpy.ops.mesh.primitive_plane_add(size=12, location=(0, 0, 0))
    back = bpy.context.active_object
    back.name = "mattscheibe"
    mat = bpy.data.materials.new("mattscheibe")
    mat.use_nodes = True
    t = mat.node_tree
    t.nodes.clear()
    out = node(t, "ShaderNodeOutputMaterial")
    em = node(t, "ShaderNodeEmission")
    tc = node(t, "ShaderNodeTexCoord")
    sep = node(t, "ShaderNodeSeparateXYZ")
    mx = node(t, "ShaderNodeMath", operation="MULTIPLY_ADD")
    my = node(t, "ShaderNodeMath", operation="MULTIPLY_ADD")
    for m_ in (mx, my):
        m_.inputs[1].default_value = 0.25
        m_.inputs[2].default_value = 0.5
    comb = node(t, "ShaderNodeCombineXYZ")
    mix = node(t, "ShaderNodeMix", data_type="RGBA")
    t.links.new(tc.outputs["Object"], sep.inputs[0])
    t.links.new(sep.outputs["X"], mx.inputs[0])
    t.links.new(sep.outputs["Y"], my.inputs[0])
    t.links.new(mx.outputs[0], comb.inputs["X"])
    t.links.new(my.outputs[0], comb.inputs["Y"])
    comb.inputs["Z"].default_value = 1.0
    sock(mix.inputs, "A_Color").default_value = (1, 1, 1, 1)
    t.links.new(comb.outputs[0], sock(mix.inputs, "B_Color"))
    t.links.new(sock(mix.outputs, "Result_Color"), em.inputs["Color"])
    t.links.new(em.outputs[0], out.inputs["Surface"])
    back.data.materials.append(mat)
    back["mix"] = mix.name

    # Raumlicht aus mehreren Höhen: flache und steile Facetten finden je eine Lampe
    sun = []
    for k, (tilt, energy) in enumerate([(8, 0.08), (30, 0.3), (52, 0.3), (72, 0.3), (86, 0.3)]):
        sd = bpy.data.lights.new(f"lampe{k}", "SUN")
        sd.energy = energy
        sd.angle = math.radians(7)
        o = link(bpy.data.objects.new(f"lampe{k}", sd))
        o["tilt"] = tilt
        sun.append(o)

    mask = bpy.data.materials.new("maske")
    mask.use_fake_user = True
    mask.use_nodes = True
    mt = mask.node_tree
    mt.nodes.clear()
    mo = node(mt, "ShaderNodeOutputMaterial")
    me = node(mt, "ShaderNodeEmission")
    mt.links.new(me.outputs[0], mo.inputs["Surface"])

    nm = bpy.data.materials.new("normale")
    nm.use_fake_user = True
    nm.use_nodes = True
    nt = nm.node_tree
    nt.nodes.clear()
    no = node(nt, "ShaderNodeOutputMaterial")
    ne = node(nt, "ShaderNodeEmission")
    geo = node(nt, "ShaderNodeNewGeometry")
    sc = node(nt, "ShaderNodeVectorMath", operation="MULTIPLY_ADD")
    sc.inputs[1].default_value = (0.5, 0.5, 0.5)
    sc.inputs[2].default_value = (0.5, 0.5, 0.5)
    nt.links.new(geo.outputs["Normal"], sc.inputs[0])
    nt.links.new(sc.outputs[0], ne.inputs["Color"])
    nt.links.new(ne.outputs[0], no.inputs["Surface"])
    return s, back, mat, mix, sun, mask, world, nm


def glass_material(meta, thick):
    m = bpy.data.materials.new("glas")
    m.use_nodes = True
    m.surface_render_method = "DITHERED"
    m.use_raytrace_refraction = True
    if hasattr(m, "thickness_mode"):
        m.thickness_mode = "SLAB" if meta["kind"] not in ("drop", "rocaille", "crystal") else "SPHERE"
    t = m.node_tree
    p = t.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (1, 1, 1, 1)
    p.inputs["Transmission Weight"].default_value = 1.0
    p.inputs["Roughness"].default_value = meta["rough"]
    p.inputs["IOR"].default_value = meta["ior"]
    if meta["film"] > 0:
        p.inputs["Thin Film Thickness"].default_value = meta["film"]
        p.inputs["Thin Film IOR"].default_value = meta["film_ior"]
    out = t.nodes["Material Output"]
    if "Thickness" in out.inputs:
        val = t.nodes.new("ShaderNodeValue")
        val.outputs[0].default_value = thick
        t.links.new(val.outputs[0], out.inputs["Thickness"])
    return m


def thread_material():
    m = bpy.data.materials.new("faden")
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (0.95, 0.95, 0.93, 1)
    p.inputs["Roughness"].default_value = 0.5
    p.inputs["Transmission Weight"].default_value = 0.35
    p.inputs["Subsurface Weight"].default_value = 0.6
    return m


# ---------- Messen und Speichern ----------

def thickness_map(obj):
    dg = bpy.context.evaluated_depsgraph_get()
    bvh = BVHTree.FromObject(obj, dg)
    out = np.zeros((RES, RES), dtype=np.float32)
    down = Vector((0, 0, -1))
    px = 2.0 / RES
    for j in range(RES):
        y = -1.0 + (j + 0.5) * px  # Zeile 0 = unten, wie Blender-Bilder
        for i in range(RES):
            x = -1.0 + (i + 0.5) * px
            o = Vector((x, y, 5.0))
            inside, total, zin = False, 0.0, 0.0
            for _ in range(10):
                loc, _n, _idx, dist = bvh.ray_cast(o, down)
                if loc is None:
                    break
                if inside:
                    total += zin - loc.z
                else:
                    zin = loc.z
                inside = not inside
                o = loc + down * 1e-4
            out[j, i] = total
    return out


def save_float(path, arr_rgba):
    img = bpy.data.images.new("tmp", RES, RES, alpha=True, float_buffer=True)
    img.pixels.foreach_set(arr_rgba.astype(np.float32).ravel())
    img.filepath_raw = path
    img.file_format = "OPEN_EXR"
    img.save()
    bpy.data.images.remove(img)


def load_pixels(path):
    img = bpy.data.images.load(path, check_existing=False)
    a = np.empty(RES * RES * 4, dtype=np.float32)
    img.pixels.foreach_get(a)
    bpy.data.images.remove(img)
    return a.reshape(RES, RES, 4)


def render(path, depth="16", mode="RGB"):
    s = bpy.context.scene
    s.render.image_settings.color_depth = depth
    s.render.image_settings.color_mode = mode
    s.render.filepath = path
    bpy.ops.render.render(write_still=True)


PREVIEW_COLORS = [(0.15, 0.4, 1.0), (1.0, 0.3, 0.6), (0.2, 0.85, 0.5), (1.0, 0.65, 0.15), (0.6, 0.3, 1.0), (0.2, 0.85, 0.95)]


def make_preview(d, meta, idx):
    light = load_pixels(os.path.join(d, "light.exr"))[..., :3]
    thick = load_pixels(os.path.join(d, "thick.exr"))[..., 0]
    mask = load_pixels(os.path.join(d, "mask.exr"))[..., 3]
    glint = np.zeros_like(light)
    c = np.array(PREVIEW_COLORS[idx % len(PREVIEW_COLORS)], dtype=np.float32)
    if meta["kind"] == "dichroic":
        c = np.array([0.97, 0.97, 0.97], dtype=np.float32)
    sigma = -np.log(np.clip(c, 0.02, 1.0)) * 6.0
    col = light * np.exp(-sigma[None, None, :] * thick[..., None] * mask[..., None]) + glint * 0.6
    col = col / (1.0 + col * 0.15)
    col = np.clip(col, 0, 1) ** (1 / 2.2)
    rgba = np.concatenate([col, np.ones((RES, RES, 1), np.float32)], axis=2)
    img = bpy.data.images.new("vorschau", RES, RES, alpha=True)
    img.pixels.foreach_set(rgba.ravel())
    img.filepath_raw = os.path.join(d, "preview.png")
    img.file_format = "PNG"
    img.save()
    bpy.data.images.remove(img)


def clear_piece(keep):
    for o in list(bpy.data.objects):
        if o.name not in keep:
            bpy.data.objects.remove(o)
    for coll in (bpy.data.meshes, bpy.data.curves, bpy.data.materials):
        for b in list(coll):
            if b.users == 0:
                coll.remove(b)


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    arg = lambda name, default: argv[argv.index(name) + 1] if name in argv else default
    out_dir = os.path.abspath(arg("--out", "teile"))
    worker, workers = int(arg("--worker", "0")), int(arg("--workers", "1"))
    only = arg("--only", "")
    cat = catalog()
    idxs = [int(x) for x in only.split(",")] if only else [i for i in range(len(cat)) if i % workers == worker]

    s, back, back_mat, mix, sun, mask_mat, world, normal_mat = setup_scene()
    w_gain = world.node_tree.nodes[world["gain"]]
    w_map = world.node_tree.nodes[world["map"]]
    keep = {"kamera", "mattscheibe", "lampe0", "lampe1", "lampe2", "lampe3", "lampe4"}
    os.makedirs(out_dir, exist_ok=True)
    for idx in idxs:
        kind, v = cat[idx]
        d = os.path.join(out_dir, f"p{idx:03d}")
        if os.path.exists(os.path.join(d, "meta.json")):
            continue
        os.makedirs(d, exist_ok=True)
        t0 = time.time()
        rng = Rng(1000 + idx)
        clear_piece(keep)
        obj, extra, meta = build(kind, v, rng)
        dims = obj.dimensions
        # Eevees Dicken-Näherung: bei flachen Teilen zu große Werte lassen die Strahlen ins Leere laufen
        thick_mean = float(dims.z) * 0.8 if kind in ("drop", "rocaille", "crystal") else min(float(dims.z) * 0.8, 0.2)
        obj.data.materials.clear()
        obj.data.materials.append(glass_material(meta, thick_mean))
        if extra:
            tm = thread_material()
            for e in extra:
                e.data.materials.append(tm)

        # 1 · Licht: Teil vor weißer Mattscheibe
        for l in sun:
            l.hide_render = True
        back.hide_render = False
        s.render.film_transparent = False
        sock(mix.inputs, "Factor_Float").default_value = 0.0
        render(os.path.join(d, "light.exr"))
        # 2 · Ablenkung: Mattscheibe zeigt ihre eigenen Koordinaten
        sock(mix.inputs, "Factor_Float").default_value = 1.0
        render(os.path.join(d, "refr.exr"), depth="32")
        # 3 · Deckung
        back.hide_render = True
        s.render.film_transparent = True
        bpy.context.view_layer.material_override = mask_mat
        render(os.path.join(d, "mask.exr"), mode="RGBA")
        bpy.context.view_layer.material_override = None
        # 4 · Oberflächenneigung
        bpy.context.view_layer.material_override = normal_mat
        back.hide_render = True
        s.render.film_transparent = True
        render(os.path.join(d, "normal.exr"), mode="RGBA")
        bpy.context.view_layer.material_override = None
        s.render.film_transparent = False
        back.hide_render = False
        # 5 · Dicke
        th = thickness_map(obj)
        save_float(os.path.join(d, "thick.exr"), np.stack([th, th, th, np.ones_like(th)], axis=-1))

        meta["index"] = idx
        meta["thick_max"] = float(th.max())
        meta["seconds"] = round(time.time() - t0, 1)
        meta["hull"] = [[round(float(x), 4), round(float(y), 4)] for x, y in meta["hull"]]
        make_preview(d, meta, idx)
        with open(os.path.join(d, "meta.json"), "w") as f:
            json.dump(meta, f, indent=1)
        print(f"TEIL {idx:3d} {kind:9s} fertig in {meta['seconds']} s", flush=True)


main()
