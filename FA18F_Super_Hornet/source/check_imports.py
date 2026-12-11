import bpy,json
from pathlib import Path
from mathutils import Vector
BASE=Path(__file__).resolve().parents[1]
report={}
for suffix in ['glb','fbx']:
 bpy.ops.wm.read_factory_settings(use_empty=True)
 if suffix=='glb':bpy.ops.import_scene.gltf(filepath=str(BASE/'FA18F_SuperHornet_LOD0.glb'))
 else:bpy.ops.import_scene.fbx(filepath=str(BASE/'FA18F_SuperHornet_LOD0.fbx'))
 meshes=[o for o in bpy.context.scene.objects if o.type=='MESH' and o.name.startswith('FA18F_')]
 arm=[o for o in bpy.context.scene.objects if o.type=='ARMATURE']
 expected=json.loads((BASE/'asset_stats.json').read_text())
 assert len(meshes)==expected['mesh_objects'],(suffix,len(meshes));assert len(arm)==1
 assert len(arm[0].data.bones)>=expected['bones']
 acts=[a.name for a in bpy.data.actions]
 assert all(any(key in a for a in acts) for key in ['Gear_Retract','Canopy_Open','Wing_Fold','Tailhook_Down','Refuel_Probe_Extend','Launch_Bar_Down','Control_Surfaces'])
 report[suffix]={'mesh_objects':len(meshes),'bones':len(arm[0].data.bones),'animation_names':acts,'import_succeeded':True}
 if suffix=='glb':
  # Verify moving joints actually move vertices in imported geometry.
  rig=arm[0];action=next(a for a in bpy.data.actions if 'Gear_Retract' in a.name);rig.animation_data.action=action
  values=[]
  for frame in [1,61]:
   bpy.context.scene.frame_set(frame);bpy.context.view_layer.update()
   obj=next(o for o in meshes if 'Wheel_Nose' in o.name)
   ev=obj.evaluated_get(bpy.context.evaluated_depsgraph_get());points=[obj.matrix_world@v.co for v in ev.data.vertices]
   values.append(tuple(sum((p for p in points),Vector())/len(points)))
  report[suffix]['nose_wheel_centers_by_animation_frame']=values
  assert (Vector(values[1])-Vector(values[0])).length>.5,values
(BASE/'import_validation.json').write_text(json.dumps(report,indent=2))
print('IMPORT_VALIDATION',json.dumps(report))
