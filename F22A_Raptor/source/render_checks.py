"""Render the exported source geometry and check selected animation poses."""
import bpy,json,sys
from pathlib import Path
from mathutils import Vector
BASE=Path(__file__).resolve().parents[1]
bpy.ops.wm.open_mainfile(filepath=str(BASE/'F22A_Raptor.blend'))
s=bpy.context.scene;cam=s.camera;rig=bpy.data.objects['F22A_Rig'];s.cycles.use_denoising=False;s.cycles.samples=24
s.render.resolution_x=1500;s.render.resolution_y=975
report={}
def render(name,loc,target,scale):
 if '--poses-only' in sys.argv:return
 cam.location=loc;cam.rotation_euler=(0,0,0) if name=='Top' else (Vector(target)-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.ortho_scale=scale
 s.render.filepath=str(BASE/'previews'/('F22A_'+name+'.png'));bpy.ops.render.render(write_still=True)
def bounds(name):
 ob=bpy.data.objects['F22A_'+name];ev=ob.evaluated_get(bpy.context.evaluated_depsgraph_get());pts=[ob.matrix_world@v.co for v in ev.data.vertices]
 return {'center':list(sum(pts,Vector())/len(pts)),'min':[min(p[i] for p in pts) for i in range(3)],'max':[max(p[i] for p in pts) for i in range(3)]}
def pose(action,frame):
 rig.animation_data.action=bpy.data.actions[action];s.frame_set(frame);bpy.context.view_layer.update()
s.cycles.samples=64;s.render.resolution_x=1700;s.render.resolution_y=1100
render('Hero',(-18,-23,9.5),(-.2,0,2.0),22.5)
s.cycles.samples=40;s.render.resolution_x=1500;s.render.resolution_y=975
render('Rear',(17,-21,9.5),(1.2,0,2),22.4)
s.cycles.samples=24
render('Top',(0,0,28),(0,0,0),22.5)
render('Front',(-27,0,2.6),(0,0,2.6),15.7)
render('Side',(0,-28,2.6),(0,0,2.6),20.8)
pose('Gear_Retract',61)
for name in ['Wheel_Nose','Wheel_Main_L','Wheel_Main_R']:
 report[name]=bounds(name);assert report[name]['min'][2]>1.4,(name,report[name])
for name in ['Gear_Nose','Gear_Main_L','Gear_Main_R','Brace_Nose_L','Brace_Nose_R','Brace_Main_L','Brace_Main_R']:
 report[name]=bounds(name);assert report[name]['min'][2]>1.2,(name,report[name])
bpy.data.objects['Preview floor'].hide_render=True
render('Gear_Up',(-18,-23,10),(0,0,2.0),22.5)
# Store this gear pose so the bays can be viewed in a combined static flight pose.
gear_pose={b.name:(b.rotation_quaternion.copy(),b.location.copy(),b.scale.copy()) for b in rig.pose.bones if any(t in b.name for t in ['Gear','Wheel','Brace','Door_Nose','Door_Main'])}
pose('Main_Bay_Open',31)
for name in ['Main_Bay_Door_L','Main_Bay_Door_R']:
 report[name]=bounds(name);assert report[name]['min'][2]<.35,(name,report[name])
main_pose={b.name:(b.rotation_quaternion.copy(),b.location.copy(),b.scale.copy()) for b in rig.pose.bones if b.name.startswith('Main_Bay_Door')}
pose('Side_Bays_Open',40)
for name in ['Store_Side_L','Store_Side_R']:
 report[name]=bounds(name);assert abs(report[name]['center'][1])>2.1,(name,report[name])
rig.animation_data.action=None
for name,(r,l,sc) in (gear_pose|main_pose).items():
 b=rig.pose.bones[name];b.rotation_quaternion=r;b.location=l;b.scale=sc
bpy.context.view_layer.update()
data=bpy.data.lights.new('Bay preview fill','AREA');data.energy=2600;data.shape='DISK';data.size=9
light=bpy.data.objects.new('Bay preview fill',data);s.collection.objects.link(light);light.location=(-3,-5,-9)
light.rotation_euler=(Vector((0,0,1.7))-light.location).to_track_quat('-Z','Y').to_euler()
render('Bays_Open',(-11,-13,-17),(0,0,1.8),22.0)
light.hide_render=True
bpy.data.objects['Preview floor'].hide_render=False
pose('Canopy_Open',31);report['Canopy']=bounds('Canopy');assert report['Canopy']['max'][2]>4.3
render('Cockpit_Open',(-11,-10,7.8),(-5.05,0,2.8),6.7)
pose('Tailhook_Down',31);report['Tailhook']=bounds('Tailhook');assert report['Tailhook']['min'][2]<.5
pose('Nozzle_Vector',16);report['Nozzle_L']=bounds('Nozzle_L')
(BASE/'pose_validation.json').write_text(json.dumps(report,indent=2));print('POSE_VALIDATION',json.dumps(report),flush=True)
