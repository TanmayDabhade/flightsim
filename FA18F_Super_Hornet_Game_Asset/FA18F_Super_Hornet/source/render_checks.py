"""Actual geometry views and checks of the animated poses."""
import bpy,json,math
from pathlib import Path
from mathutils import Vector
BASE=Path(__file__).resolve().parents[1]
bpy.ops.wm.open_mainfile(filepath=str(BASE/'FA18F_SuperHornet.blend'))
s=bpy.context.scene;cam=s.camera;rig=bpy.data.objects['FA18F_Rig'];s.cycles.use_denoising=False;s.cycles.samples=48
s.render.resolution_x=1500;s.render.resolution_y=1000
report={}
def render(name,loc,target,scale):
 cam.location=loc;cam.rotation_euler=(0,0,0) if name=='Top' else (Vector(target)-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.ortho_scale=scale
 s.render.filepath=str(BASE/'previews'/('FA18F_'+name+'.png'));bpy.ops.render.render(write_still=True)
def bounds(name):
 ob=bpy.data.objects['FA18F_'+name];ev=ob.evaluated_get(bpy.context.evaluated_depsgraph_get());pts=[ob.matrix_world@v.co for v in ev.data.vertices]
 return {'center':list(sum(pts,Vector())/len(pts)),'min':[min(p[i] for p in pts) for i in range(3)],'max':[max(p[i] for p in pts) for i in range(3)]}
def pose(act,frame):
 rig.animation_data.action=bpy.data.actions[act];s.frame_set(frame);bpy.context.view_layer.update()
s.cycles.samples=96;s.render.resolution_x=1800;s.render.resolution_y=1150
render('Hero_Final',(-18,-22,9.4),(-.2,0,2),22)
s.cycles.samples=48;s.render.resolution_x=1500;s.render.resolution_y=1000
render('Rear_Final',(15,-20,10),(1,0,2),22.4)
s.cycles.samples=24;s.render.resolution_x=1400;s.render.resolution_y=900
render('Top',(0,0,27),(0,0,0),22.2)
render('Front',(-27,0,2.45),(0,0,2.45),15.7)
render('Side',(0,-28,2.5),(0,0,2.5),20.2)
pose('Gear_Retract',61)
for name in ['Wheel_Nose_L','Wheel_Nose_R','Wheel_Main_L','Wheel_Main_R']:
 report[name]=bounds(name);assert report[name]['min'][2]>1.4,(name,report[name])
for name in ['Gear_Nose','Gear_Main_L','Gear_Main_R','Brace_Nose_L','Brace_Nose_R','Brace_Main_L','Brace_Main_R']:
 report[name]=bounds(name);assert report[name]['min'][2]>.95,(name,report[name])
bpy.data.objects['Preview floor'].hide_render=True
render('Gear_Up',(-18,-22,8.7),(0,0,2),22.0)
bpy.data.objects['Preview floor'].hide_render=False
pose('Wing_Fold',61)
for name in ['Store_Tip_L','Store_Tip_R']:
 report[name]=bounds(name);assert report[name]['center'][2]>4.0,(name,report[name]);assert abs(report[name]['center'][1])<4.66,(name,report[name])
render('Wings_Folded',(-18,-22,10.8),(0,0,2.1),22.0)
pose('Canopy_Open',31)
report['Canopy']=bounds('Canopy');assert report['Canopy']['max'][2]>4
render('Cockpit_Open',(-11,-10,7.5),(-3.9,0,2.8),7.5)
pose('Tailhook_Down',31);report['Tailhook']=bounds('Tailhook');assert report['Tailhook']['min'][2]<.5
(BASE/'pose_validation.json').write_text(json.dumps(report,indent=2));print('POSE_VALIDATION',json.dumps(report),flush=True)
