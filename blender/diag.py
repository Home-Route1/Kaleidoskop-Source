"""Prüfbild: Teil vor einem Schachbrett, so wie die App es aus den Renderings zusammensetzt.

    blender -b --factory-startup --python diag.py -- probe
"""
import bpy
import os
import sys

import numpy as np

RES = 512


def load(path):
    img = bpy.data.images.load(path, check_existing=False)
    w, h = img.size
    a = np.empty(w * h * 4, dtype=np.float32)
    img.pixels.foreach_get(a)
    bpy.data.images.remove(img)
    return a.reshape(h, w, 4)


def save_png(path, rgb):
    rgba = np.concatenate([np.clip(rgb, 0, 1), np.ones(rgb.shape[:2] + (1,))], axis=2).astype(np.float32)
    img = bpy.data.images.new("d", rgb.shape[1], rgb.shape[0], alpha=True)
    img.pixels.foreach_set(rgba.ravel())
    img.filepath_raw = path
    img.file_format = "PNG"
    img.save()
    bpy.data.images.remove(img)


def checker(x, y):
    # buntes Schachbrett als Hintergrund
    c = ((np.floor(x * 6) + np.floor(y * 6)) % 2).astype(np.float32)
    stripes = 0.5 + 0.5 * np.sin(x * 40.0)
    r = 0.25 + 0.75 * c
    g = 0.3 + 0.7 * (1 - c) * stripes
    b = 0.35 + 0.5 * (1 - c)
    return np.stack([r, g, b], axis=-1)


root = sys.argv[sys.argv.index("--") + 1]
rows = []
for d in sorted(os.listdir(root)):
    p = os.path.join(root, d)
    if not os.path.isdir(p) or not os.path.exists(os.path.join(p, "meta.json")):
        continue
    light = load(os.path.join(p, "light.exr"))[..., :3]
    refr = load(os.path.join(p, "refr.exr"))[..., :3]
    mask = load(os.path.join(p, "mask.exr"))[..., 3:4]
    nrm = load(os.path.join(p, "normal.exr"))[..., :3] * 2 - 1
    nrm /= np.maximum(np.linalg.norm(nrm, axis=-1, keepdims=True), 1e-4)
    # Glanzlichter wie in der App: mehrere Raumlichter, Halbvektor mit Blick von oben
    glint = np.zeros_like(nrm)
    for el, az in [(25, 30), (40, 140), (55, 250), (35, 320)]:
        e, a = np.radians(el), np.radians(az)
        L = np.array([np.cos(a) * np.cos(e), np.sin(a) * np.cos(e), np.sin(e)])
        H = L + np.array([0, 0, 1.0]); H /= np.linalg.norm(H)
        glint += 4.0 * np.clip((nrm * H).sum(-1, keepdims=True), 0, 1) ** 250
    px = (np.arange(RES) + 0.5) / RES * 2 - 1
    X, Y = np.meshgrid(px, px)
    # Gesehene Stelle der Mattscheibe: Verlauf geteilt durch durchgelassenes Licht
    sx = (refr[..., 0] / np.maximum(light[..., 0], 1e-3) - 0.5) * 4
    sy = (refr[..., 1] / np.maximum(light[..., 1], 1e-3) - 0.5) * 4
    off = np.hypot(sx - X, sy - Y) * mask[..., 0]
    print(d, "Ablenkung max %.3f  mittel %.3f  Licht min %.2f mittel %.2f" % (
        off.max(), off[mask[..., 0] > 0.5].mean() if (mask > 0.5).any() else 0,
        light[mask[..., 0] > 0.5].min() if (mask > 0.5).any() else 0, light[mask[..., 0] > 0.5].mean() if (mask > 0.5).any() else 0))
    bg = checker(X, Y)
    seen = checker(sx, sy)
    thick = load(os.path.join(p, "thick.exr"))[..., :1]
    cols = [(0.15, 0.4, 1.0), (1.0, 0.3, 0.6), (0.2, 0.85, 0.5), (1.0, 0.65, 0.15), (0.6, 0.3, 1.0), (0.2, 0.85, 0.95)]
    c = np.array(cols[len(rows) % len(cols)], np.float32)
    tint = np.exp(-(-np.log(c) * 5.0)[None, None, :] * thick)
    t = light * tint  # Durchlass inkl. Fresnel, Totalreflexion und Farbe nach Dicke
    comp = bg * (1 - mask) + mask * (t * seen + glint)
    comp = comp / (1 + comp * 0.2)
    heat = np.stack([np.clip(off * 8, 0, 1)] * 3, axis=-1)
    rows.append(np.concatenate([comp ** (1 / 2.2), np.clip(light, 0, 1) ** (1 / 2.2), heat], axis=1))
sheet = np.concatenate(rows, axis=0)
save_png(os.path.join(root, "diag.png"), sheet)
