import bpy, time, sys
s = bpy.context.scene
print("ENGINES", [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items])
s.render.engine = 'BLENDER_EEVEE' if 'BLENDER_EEVEE' in [e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items] else 'BLENDER_EEVEE_NEXT'
e = s.eevee
print("EEVEE props:", sorted(p.identifier for p in e.bl_rna.properties if any(k in p.identifier for k in ['sample','ray','fast_gi','overscan','shadow','horizon','denoise'])))
print("VIEW", [v.identifier for v in bpy.types.ColorManagedViewSettings.bl_rna.properties['view_transform'].enum_items][:12])
m = bpy.data.materials.new("x")
print("MAT props:", sorted(p.identifier for p in m.bl_rna.properties if any(k in p.identifier for k in ['method','raytrace','thickness','transmission','blend','surface'])))
bpy.ops.mesh.primitive_uv_sphere_add()
m.use_nodes = True
p = m.node_tree.nodes.get("Principled BSDF")
print("PRINC inputs:", [i.name for i in p.inputs])
s.render.resolution_x = s.render.resolution_y = 256
s.eevee.taa_render_samples = 32
s.render.filepath = "/tmp/claude-1000/probe.png"
t = time.time(); bpy.ops.render.render(write_still=True); print("RENDER_OK", time.time()-t)
print("GPU", bpy.context.preferences.system.gpu_backend if hasattr(bpy.context.preferences.system,'gpu_backend') else '?')
