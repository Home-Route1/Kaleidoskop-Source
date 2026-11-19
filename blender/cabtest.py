import bpy, sys, math, numpy as np
sys.argv = [sys.argv[0], "--"]
exec(open("render_pieces.py").read().replace("\nmain()\n", "\n"))
s, back, mat, mix, sun, mask, world, nm = setup_scene()
sock(mix.inputs, "Factor_Float").default_value = 0.0
keep = {"kamera", "mattscheibe", "lampe0", "lampe1", "lampe2", "lampe3", "lampe4"}
def test(label, kind, idx, raytrace=True, mode="SLAB"):
    clear_piece(keep)
    obj, extra, meta = build(kind, 0, Rng(1000 + idx))
    m = glass_material(meta, obj.dimensions.z * 0.8); m.use_raytrace_refraction = raytrace; m.thickness_mode = mode
    obj.data.materials.clear(); obj.data.materials.append(m)
    render("/tmp/claude-1000/cab.exr")
    img = bpy.data.images.load("/tmp/claude-1000/cab.exr"); a = np.array(img.pixels[:]).reshape(512, 512, 4); bpy.data.images.remove(img)
    print(label, "Mitte", a[256, 256, :3].round(2), "Bbox z", round(min(v.co.z for v in obj.data.vertices), 3), round(max(v.co.z for v in obj.data.vertices), 3), "loc", tuple(round(x, 3) for x in obj.location))
test("Linse SLAB", "cabochon", 62)
test("Linse SPHERE", "cabochon", 62, mode="SPHERE")
test("Linse ohne RT", "cabochon", 62, raytrace=False)
test("Tropfen", "drop", 100)
