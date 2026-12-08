"""Render orthographic checks and an in-flight pose from the finished source file."""
import bpy,math,json
from pathlib import Path
from mathutils import Vector
BASE=Path(__file__).resolve().parents[1]
bpy.ops.wm.open_mainfile(filepath=str(BASE/'F16C_Refined.blend'))
s=bpy.context.scene;cam=s.camera;rig=bpy.data.objects['F16C_Rig']
s.cycles.samples=32;s.render.resolution_x=1400;s.render.resolution_y=900
checks=[]
for name,loc,target,scale in [('Side',(0,-24,2.45),(0,0,2.45),17.2),('Top',(0,0,24),(0,0,0),18.2),('Front',(-24,0,2.30),(0,0,2.30),12.6)]:
 cam.location=loc
 if name=='Top':cam.rotation_euler=(0,0,0)
 else:cam.rotation_euler=(Vector(target)-cam.location).to_track_quat('-Z','Y').to_euler()
 cam.data.ortho_scale=scale;s.render.filepath=str(BASE/'previews'/('F16C_Refined_'+name+'.png'));bpy.ops.render.render(write_still=True)
rig.animation_data.action=bpy.data.actions['Gear_Retract'];s.frame_set(61);bpy.context.view_layer.update()
for name in ['Wheel_Nose','Wheel_Main_L','Wheel_Main_R']:
 ob=bpy.data.objects['F16C_'+name];ev=ob.evaluated_get(bpy.context.evaluated_depsgraph_get());pts=[ob.matrix_world@v.co for v in ev.data.vertices]
 center=sum(pts,Vector())/len(pts);bounds=[[min(p[i] for p in pts),max(p[i] for p in pts)] for i in range(3)]
 checks.append({'object':name,'retracted_center':list(center),'retracted_bounds_xyz':bounds});assert bounds[2][0]>.9,(name,bounds)
(BASE/'gear_pose_validation.json').write_text(json.dumps(checks,indent=2))
bpy.data.objects['Preview floor'].hide_render=True
cam.location=(-15,-18,9);cam.rotation_euler=(Vector((0,0,1.8))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.ortho_scale=18.2
s.render.filepath=str(BASE/'previews'/'F16C_Refined_Gear_Up.png');bpy.ops.render.render(write_still=True)
print('POSE CHECKS COMPLETE',checks,flush=True)
