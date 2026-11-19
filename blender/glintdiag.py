import bpy, os, sys
import numpy as np
root = sys.argv[sys.argv.index("--") + 1]
def load(p):
    img = bpy.data.images.load(p, check_existing=False); w, h = img.size
    a = np.empty(w*h*4, np.float32); img.pixels.foreach_get(a); bpy.data.images.remove(img); return a.reshape(h, w, 4)
rows = []
for d in sorted(os.listdir(root)):
    p = os.path.join(root, d)
    if not os.path.exists(os.path.join(p, "meta.json")): continue
    gl = [load(os.path.join(p, f"glint_{k}.exr"))[..., :3] for k in (0, 2, 4, 6)]
    print(d, "Glanz max", ["%.2f" % g.max() for g in gl], "Anteil >0.1: %.3f %%" % (100*np.mean(np.max(gl[0], -1) > 0.1)))
    rows.append(np.concatenate([np.clip(g * 2, 0, 1) ** (1/2.2) for g in gl], axis=1))
s = np.concatenate(rows, 0); rgba = np.concatenate([s, np.ones(s.shape[:2] + (1,))], 2).astype(np.float32)
img = bpy.data.images.new("g", s.shape[1], s.shape[0], alpha=True); img.pixels.foreach_set(rgba.ravel())
img.filepath_raw = os.path.join(root, "glint.png"); img.file_format = "PNG"; img.save()
