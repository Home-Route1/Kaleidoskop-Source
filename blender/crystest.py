import bpy, sys, math, numpy as np
sys.argv = [sys.argv[0], "--"]
exec(open("render_pieces.py").read().replace("\nmain()\n", "\n"))
s, back, mat, mix, sun, mask = setup_scene()
for kind, idx in [("crystal", 46), ("fluted", 1)]:
    clear_piece({"kamera", "mattscheibe", "lampe0", "lampe1", "lampe2", "lampe3"})
    obj, extra, meta = build(kind, 2, Rng(1000 + idx))
    obj.data.materials.clear(); obj.data.materials.append(glass_material(meta, obj.dimensions.z * 0.8))
    back.hide_render = True
    for l in sun:
        l.hide_render = False; l.rotation_euler = (math.radians(l["tilt"]), 0, 0)
    for shadows in (True, False):
        s.eevee.use_shadows = shadows
        render(f"/tmp/claude-1000/ct_{kind}_{shadows}.exr")
        img = bpy.data.images.load(f"/tmp/claude-1000/ct_{kind}_{shadows}.exr"); a = np.array(img.pixels[:]).reshape(-1, 4)
        print(kind, "Schatten", shadows, "max", a[:, :3].max(), "verts", len(obj.data.vertices), "mat", obj.active_material.name if obj.active_material else None)
