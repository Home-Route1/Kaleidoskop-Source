"""Renderings der Glasteile für die App packen.

    blender -b --factory-startup --python pack_pieces.py -- teile ../kaleidoskop-app/assets

Ergebnis:
    pieces.bin   je Teil drei Karten zu 256 × 256, Zeile 0 oben:
                 A  RGBA16F  Licht rgb (durchgelassen), Deckung
                 B  RGBA16F  Ablenkung x, y (normierte Koordinaten), Dicke (0..1), frei
                 C  RG8      Neigung der Oberfläche x, y (-1..1 → 0..255)
    pieces.json  Art, Umriss, Maße und Lage der Karten in pieces.bin
"""
import bpy
import json
import os
import sys

import numpy as np

SRC = 512
OUT = 256


def load(path):
    img = bpy.data.images.load(path, check_existing=False)
    a = np.empty(SRC * SRC * 4, dtype=np.float32)
    img.pixels.foreach_get(a)
    bpy.data.images.remove(img)
    return a.reshape(SRC, SRC, 4)[::-1]  # Blender beginnt unten, die App oben


def blur(a, w, r=2):
    """Deckungsgewichtete Weichzeichnung: glättet das Raytracing-Rauschen, ohne über Kanten zu verschmieren"""
    acc = np.zeros_like(a)
    wsum = np.zeros(w.shape + (1,), np.float32)
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            k = np.exp(-(dx * dx + dy * dy) / (r * r))
            ww = np.roll(np.roll(w, dy, 0), dx, 1)[..., None] * k
            acc += np.roll(np.roll(a, dy, 0), dx, 1) * ww
            wsum += ww
    return acc / np.maximum(wsum, 1e-6)


def down(a):
    return a.reshape(OUT, 2, OUT, 2, -1).mean(axis=(1, 3))


def main():
    argv = sys.argv[sys.argv.index("--") + 1:]
    src, dst = argv[0], argv[1]
    os.makedirs(dst, exist_ok=True)
    dirs = sorted(d for d in os.listdir(src) if os.path.exists(os.path.join(src, d, "meta.json")))
    px = (np.arange(SRC) + 0.5) / SRC * 2 - 1
    X, Y = np.meshgrid(px, -px)  # Zeile 0 oben: y = +1
    pieces = []
    with open(os.path.join(dst, "pieces.bin"), "wb") as out:
        for d in dirs:
            p = os.path.join(src, d)
            meta = json.load(open(os.path.join(p, "meta.json")))
            light = load(os.path.join(p, "light.exr"))[..., :3]
            refr = load(os.path.join(p, "refr.exr"))[..., :3]
            mask = load(os.path.join(p, "mask.exr"))[..., 3]
            thick = load(os.path.join(p, "thick.exr"))[..., 0]
            nrm = load(os.path.join(p, "normal.exr"))[..., :3] * 2 - 1

            inside = (mask > 0.5).astype(np.float32)
            # Gesehene Stelle der Mattscheibe → Ablenkung gegenüber dem eigenen Bildpunkt
            sx = (refr[..., 0] / np.maximum(light[..., 0], 1e-3) - 0.5) * 4
            sy = (refr[..., 1] / np.maximum(light[..., 1], 1e-3) - 0.5) * 4
            off = np.stack([sx - X, sy - Y], axis=-1) * inside[..., None]
            off = np.clip(blur(off, inside), -0.8, 0.8)
            tmax = max(float(thick.max()), 1e-4)
            nrm_xy = blur(nrm[..., :2], inside, r=1)

            a = np.concatenate([np.clip(light, 0, 4), mask[..., None]], axis=-1)
            b = np.concatenate([off, (thick / tmax)[..., None], np.zeros_like(mask)[..., None]], axis=-1)
            c = np.clip(np.round((nrm_xy * 0.5 + 0.5) * 255), 0, 255)
            a, b, c = down(a), down(b), down(c)
            area = float(down(mask[..., None]).sum()) * (2.0 / OUT) ** 2

            offset = out.tell()
            out.write(a.astype(np.float16).tobytes())
            out.write(b.astype(np.float16).tobytes())
            out.write(c.astype(np.uint8).tobytes())
            pieces.append({
                "kind": meta["kind"],
                "hull": meta["hull"],
                "half_h": meta.get("half_h", 1.0),
                "thick": tmax,
                "area": area,
                "offset": offset,
            })
            print("gepackt", d, meta["kind"], "Fläche %.2f" % area, flush=True)
    json.dump({"size": OUT, "pieces": pieces}, open(os.path.join(dst, "pieces.json"), "w"), indent=1)
    print("FERTIG", len(pieces), "Teile")


main()
