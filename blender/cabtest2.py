import bpy, sys, math, numpy as np
sys.argv = [sys.argv[0], "--"]
exec(open("render_pieces.py").read().replace("\nmain()\n", "\n"))
s, back, mat, mix, sun, mask, world, nm = setup_scene()
for l in sun: l.hide_render = True
sock(mix.inputs, "Factor_Float").default_value = 0.0
keep = {"kamera", "mattscheibe", "lampe0", "lampe1", "lampe2", "lampe3", "lampe4"}
def test(label, kind, idx, zs=None, lift=0.0, thick=None):
    clear_piece(keep)
    obj, extra, meta = build(kind, 0, Rng(1000 + idx))
    if zs:
        co = get_co(obj); co[:, 2] *= zs; set_co(obj, co)
    obj.location.z += lift
    m = glass_material(meta, thick if thick is not None else obj.dimensions.z * 0.8)
    obj.data.materials.clear(); obj.data.materials.append(m)
    render("/tmp/claude-1000/cab.exr")
    img = bpy.data.images.load("/tmp/claude-1000/cab.exr"); a = np.array(img.pixels[:]).reshape(512, 512, 4); bpy.data.images.remove(img)
    print(label, "Mitte", a[256, 256, :3].round(2), "Rand", a[256, 420, :3].round(2), "Höhe", round(obj.dimensions.z, 3))
test("Linse", "cabochon", 62)
test("Linse flacher", "cabochon", 62, zs=0.5)
test("Linse angehoben", "cabochon", 62, lift=0.2)
test("Linse Dicke 0.1", "cabochon", 62, thick=0.1)
test("Linse Dicke 0", "cabochon", 62, thick=0.0)
test("Tropfen", "drop", 100)
