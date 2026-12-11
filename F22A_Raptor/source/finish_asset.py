# Apply transforms, preserve UV maps, merge rigid subcomponents into practical mesh objects.
for ob in meshes:
 if not ob.data.uv_layers:
  bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob
  bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.uv.smart_project(island_margin=.02);bpy.ops.object.mode_set(mode='OBJECT')
# Armature with proper joint hierarchy, every mesh vertex rigidly assigned to one bone.
armdata=bpy.data.armatures.new('F22A_Rig');rig=bpy.data.objects.new('F22A_Rig',armdata);asset.objects.link(rig)
bpy.context.view_layer.objects.active=rig;rig.select_set(True);bpy.ops.object.mode_set(mode='EDIT')
for name,(head,parent) in bones.items():
 b=armdata.edit_bones.new(name);b.head=head;b.tail=Vector(bone_tails.get(name,Vector(head)+Vector((0,0,.3))))
 if parent:b.parent=armdata.edit_bones[parent]
bpy.ops.object.mode_set(mode='OBJECT');rig.show_in_front=True;rig.display_type='WIRE'
rig['description']='F-22A Raptor visual game asset; -X forward, +Z up, meters. Rigid skeletal rig.'
rig['loadout']='Six main-bay radar missiles and two side-bay infrared missiles.'
rig['not_engineering_data']=True
merged=[]
groups={part:[o for o in meshes if o.get('part')==part] for part in bones}
for part,objs in groups.items():
 if not objs:continue
 bpy.ops.object.select_all(action='DESELECT')
 for o in objs:o.select_set(True)
 bpy.context.view_layer.objects.active=objs[0];bpy.ops.object.join();ob=objs[0];ob.name='F22A_'+part
 # Make local coordinates identical to world coordinates before binding.
 bpy.context.scene.cursor.location=(0,0,0);bpy.ops.object.origin_set(type='ORIGIN_CURSOR')
 bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
 vg=ob.vertex_groups.new(name=part);vg.add(list(range(len(ob.data.vertices))),1,'REPLACE')
 mod=ob.modifiers.new('Rigid skeletal skin','ARMATURE');mod.object=rig
 ob.parent=rig;ob['rig_part']=part
 merged.append(ob)
# Remove collapsed pole edges, duplicate seam vertices and zero-area geometry.
for ob in merged:
 bm=bmesh.new();bm.from_mesh(ob.data)
 bmesh.ops.remove_doubles(bm,verts=list(bm.verts),dist=0.000001)
 bmesh.ops.dissolve_degenerate(bm,edges=list(bm.edges),dist=0.000001)
 loose=[v for v in bm.verts if not v.link_faces]
 if loose:bmesh.ops.delete(bm,geom=loose,context='VERTS')
 bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces));bm.to_mesh(ob.data);bm.free();ob.data.update()
# Triangulate once for deterministic engine import; preserve authored smooth normals.
for ob in merged:
 bpy.context.view_layer.objects.active=ob
 tr=ob.modifiers.new('Export triangles','TRIANGULATE');tr.keep_custom_normals=True;bpy.ops.object.modifier_apply(modifier=tr.name)
# Animation clips. Rotations are specified in world axes and conjugated into bone space.
def reset_pose():
 for pb in rig.pose.bones:pb.rotation_mode='QUATERNION';pb.rotation_quaternion=(1,0,0,0);pb.location=(0,0,0);pb.scale=(1,1,1)
def qworld(name,q):
 r=rig.data.bones[name].matrix_local.to_quaternion();rig.pose.bones[name].rotation_quaternion=r.inverted()@q@r

def keyall(frame):
 for pb in rig.pose.bones:
  pb.keyframe_insert('rotation_quaternion',frame=frame,group=pb.name)
  pb.keyframe_insert('scale',frame=frame,group=pb.name)
  pb.keyframe_insert('location',frame=frame,group=pb.name)
def new_action(name):
 rig.animation_data_create();act=bpy.data.actions.new(name);rig.animation_data.action=act;reset_pose();return act
act=new_action('Gear_Retract');keyall(1)
gear_rot={}
for side,s in [('L',-1),('R',1)]:
 src=Vector((.27,s*.45,-1.19));dst=Vector((1.13,-s*.15,.52));dst.normalize();dst*=src.length
 q=src.rotation_difference(dst);gear_rot['Gear_Main_'+side]=q;qworld('Gear_Main_'+side,q)
 qworld('Wheel_Main_'+side,q.inverted())
 qworld('Door_Main_'+side,Quaternion((1,0,0),-s*math.radians(75)))
 qworld('Door_Nose_'+side,Quaternion((1,0,0),-s*pi/2))
src=Vector((-.23,0,-1.34));dst=Vector((-1.2,0,.64));q=src.rotation_difference(dst);qworld('Gear_Nose',q);gear_rot['Gear_Nose']=q
qworld('Wheel_Nose',q.inverted())
for name,(aa,bb,gear_name) in brace_specs.items():
 a=Vector(aa);b=Vector(bb);pivot=Vector(bones[gear_name][0]);endpoint=pivot+gear_rot[gear_name]@(b-pivot);old=b-a;new=endpoint-a
 qworld(name,old.rotation_difference(new));rig.pose.bones[name].scale=(1,new.length/old.length,1)
keyall(61)
act=new_action('Canopy_Open');keyall(1);qworld('Canopy',Quaternion((0,1,0),math.radians(36)));keyall(31)
act=new_action('Main_Bay_Open');keyall(1)
for side,s in [('L',-1),('R',1)]:qworld('Main_Bay_Door_'+side,Quaternion((1,0,0),s*math.radians(100)))
keyall(31)
act=new_action('Side_Bays_Open');keyall(1)
for side,s in [('L',-1),('R',1)]:qworld('Side_Bay_Door_'+side,Quaternion((1,0,0),s*math.radians(105)))
keyall(20)
for side,s in [('L',-1),('R',1)]:
 name='Side_Rail_'+side
 rig.pose.bones[name].location=rig.data.bones[name].matrix_local.to_3x3().inverted()@Vector((0,s*.70,0))
keyall(40)
act=new_action('Control_Surfaces');keyall(1)
for frame,v in [(16,1),(46,-1),(61,0)]:
 for side,s in [('L',-1),('R',1)]:
  qworld('Stabilator_'+side,Quaternion((0,1,0),v*.24))
  qworld('Flap_'+side,Quaternion((0,1,0),v*.23))
  qworld('Aileron_'+side,Quaternion((0,1,0),-s*v*.20))
  qworld('Leading_Edge_'+side,Quaternion(Vector((4.38,s*4.68,0)).normalized(),-s*v*.14))
  qworld('Rudder_'+side,Quaternion(Vector((.54,s*.53,1)).normalized(),v*.24))
 keyall(frame)
act=new_action('Nozzle_Vector');keyall(1)
for frame,v in [(16,1),(46,-1),(61,0)]:
 for side in ['L','R']:qworld('Nozzle_'+side,Quaternion((0,1,0),v*math.radians(12)))
 keyall(frame)
act=new_action('Tailhook_Down');keyall(1);qworld('Tailhook',Quaternion((0,1,0),math.radians(40)));keyall(31)
act=new_action('Refuel_Door_Open');keyall(1);qworld('Refuel_Door',Quaternion((0,1,0),math.radians(-65)));keyall(31)

for act in bpy.data.actions:
 act.use_fake_user=True
 for fc in act.fcurves:
  for k in fc.keyframe_points:k.interpolation='LINEAR'
rig.animation_data.action=None;reset_pose();scene.frame_set(1)
for name,loc in [('Socket_Exhaust_L',(8.68,-.90,2.08)),('Socket_Exhaust_R',(8.68,.90,2.08)),('Socket_Pilot',(-4.70,0,3.0)),('Socket_Nose',(-9.45,0,2.06))]:
 ob=bpy.data.objects.new(name,None);asset.objects.link(ob);ob.location=loc;ob.parent=rig;ob.empty_display_size=.15

def select_asset():
 bpy.ops.object.select_all(action='DESELECT')
 for ob in asset.objects:ob.select_set(True)
 bpy.context.view_layer.objects.active=rig
for im in bpy.data.images:
 if im.source=='FILE':im.pack()
lodstats={}
if not DRAFT:
 select_asset()
 bpy.ops.export_scene.gltf(filepath=str(BASE/'F22A_Raptor_LOD0.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,export_yup=True,export_extras=True,export_cameras=False,export_lights=False)
 bpy.ops.export_scene.fbx(filepath=str(BASE/'F22A_Raptor_LOD0.fbx'),use_selection=True,object_types={'ARMATURE','MESH','EMPTY'},apply_unit_scale=True,apply_scale_options='FBX_SCALE_UNITS',axis_forward='-Z',axis_up='Y',add_leaf_bones=False,bake_anim=True,bake_anim_use_all_actions=True,bake_anim_use_nla_strips=False,path_mode='COPY',embed_textures=True)
 for level,ratio in [(1,.45),(2,.18)]:
  copies=[]
  for ob in merged:
   cp=ob.copy();cp.data=ob.data.copy();cp.animation_data_clear();asset.objects.link(cp);cp.parent=rig
   for mod in list(cp.modifiers):cp.modifiers.remove(mod)
   cp.name=ob.name+'_LOD'+str(level)
   if len(cp.data.polygons)>40:
    bpy.context.view_layer.objects.active=cp;dec=cp.modifiers.new('LOD reduction','DECIMATE');dec.ratio=ratio;dec.use_collapse_triangulate=True;bpy.ops.object.modifier_apply(modifier=dec.name)
   arm=cp.modifiers.new('Rigid skeletal skin','ARMATURE');arm.object=rig;copies.append(cp)
  bpy.ops.object.select_all(action='DESELECT');rig.select_set(True)
  for cp in copies:cp.select_set(True)
  bpy.context.view_layer.objects.active=copies[0]
  bpy.ops.export_scene.gltf(filepath=str(BASE/('F22A_Raptor_LOD%d.glb'%level)),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,export_yup=True,export_extras=True)
  lodstats['LOD'+str(level)+'_triangles']=sum(len(o.data.polygons) for o in copies)
  for cp in copies:bpy.data.objects.remove(cp,do_unlink=True)
 # Simple collision proxies are kept out of the visual exports.
 proxycoll=bpy.data.collections.new('COLLISION_PROXIES');scene.collection.children.link(proxycoll);proxies=[]
 for name,loc,size in [('UCX_F22A_Body',(-.4,0,2.0),(17.0,4.0,1.5)),('UCX_F22A_Wing_L',(3.4,-4.3,2.18),(5.3,5.0,.22)),('UCX_F22A_Wing_R',(3.4,4.3,2.18),(5.3,5.0,.22)),('UCX_F22A_Tail_L',(5.9,-1.6,3.6),(3.4,.45,2.6)),('UCX_F22A_Tail_R',(5.9,1.6,3.6),(3.4,.45,2.6))]:
  ob=box(name,loc,size,dark,bev=0)
  for c in list(ob.users_collection):c.objects.unlink(ob)
  proxycoll.objects.link(ob);proxies.append(ob)
 bpy.ops.object.select_all(action='DESELECT')
 for ob in proxies:ob.select_set(True)
 bpy.ops.export_scene.gltf(filepath=str(BASE/'F22A_Collision.glb'),export_format='GLB',use_selection=True,export_animations=False)
 proxycoll.hide_render=True;proxycoll.hide_viewport=True
# Actual-mesh studio renders; the studio is absent from every game export.
studio=bpy.data.collections.new('PREVIEW_STUDIO');scene.collection.children.link(studio)
def stage(ob):
 for c in list(ob.users_collection):c.objects.unlink(ob)
 studio.objects.link(ob);return ob
bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.012));floor=stage(bpy.context.object);floor.name='Preview floor';floor.data.materials.append(material('Studio floor',(.035,.047,.060),.04,.72))
def area(name,loc,power,size,color):
 data=bpy.data.lights.new(name,'AREA');data.energy=power;data.shape='DISK';data.size=size;data.color=color
 ob=bpy.data.objects.new(name,data);studio.objects.link(ob);ob.location=loc;ob.rotation_euler=(Vector((0,0,1.8))-ob.location).to_track_quat('-Z','Y').to_euler()
area('Key',(-7,-9,15),3100,10,(.90,.95,1))
area('Rim',(5,9,12),3600,9,(1,.91,.79))
area('Fill',(-11,6,6),1700,8,(.82,.9,1))
area('Low fill',(-6,-10,4),850,7,(.90,.94,1))
scene.world.color=(.13,.13,.13)
scene.render.engine='CYCLES';scene.cycles.device='CPU';scene.cycles.samples=16 if DRAFT else 64;scene.cycles.use_denoising=False
scene.render.resolution_x=1200 if DRAFT else 1700;scene.render.resolution_y=780 if DRAFT else 1100;scene.render.resolution_percentage=100
scene.view_settings.view_transform='AgX';scene.view_settings.look='AgX - Medium High Contrast'
scene.render.image_settings.file_format='PNG';scene.render.film_transparent=False
camera=bpy.data.cameras.new('Asset Camera');cam=bpy.data.objects.new('Asset Camera',camera);studio.objects.link(cam);scene.camera=cam
cam.location=(-18,-22,9.4);cam.rotation_euler=(Vector((-.2,0,2.0))-cam.location).to_track_quat('-Z','Y').to_euler();camera.type='ORTHO';camera.ortho_scale=22.5
select_asset();scene.frame_start=1;scene.frame_end=61
for screenob in bpy.data.screens:
 for ar in screenob.areas:
  if ar.type=='VIEW_3D':ar.spaces.active.region_3d.view_distance=23;ar.spaces.active.region_3d.view_location=(0,0,2);ar.spaces.active.clip_end=500
stats={'asset':'F-22A Raptor game asset','units':'meters','blender_axis':'-X forward, +Y right, +Z up','LOD0_triangles':sum(len(o.data.polygons) for o in merged),'mesh_objects':len(merged),'bones':len(bones),'material_count':len({m.name for o in merged for m in o.data.materials}),'animations':[a.name for a in bpy.data.actions],**lodstats}
(BASE/'asset_stats.json').write_text(json.dumps(stats,indent=2));print('ASSET_STATS',stats,flush=True)
bpy.ops.wm.save_as_mainfile(filepath=str(BASE/'F22A_Raptor.blend'),compress=True)
if '--no-render' in sys.argv:
 print('EXPORT COMPLETE (render skipped)',flush=True)
 raise SystemExit(0)
scene.render.filepath=str(PREV/('Draft_Hero.png' if DRAFT else 'F22A_Hero.png'));bpy.ops.render.render(write_still=True)
if DRAFT:
 scene.cycles.samples=16
 cam.location=(0,-25,2.45);cam.rotation_euler=(Vector((0,0,2.45))-cam.location).to_track_quat('-Z','Y').to_euler();camera.ortho_scale=20.2
 scene.render.filepath=str(PREV/'Draft_Side.png');bpy.ops.render.render(write_still=True)
 cam.location=(0,0,25);cam.rotation_euler=(0,0,0);camera.ortho_scale=22.3
 scene.render.filepath=str(PREV/'Draft_Top.png');bpy.ops.render.render(write_still=True)
else:
 cam.location=(15,-20,10);cam.rotation_euler=(Vector((1,0,2.0))-cam.location).to_track_quat('-Z','Y').to_euler();camera.ortho_scale=22.4
 scene.render.filepath=str(PREV/'F22A_Rear.png');bpy.ops.render.render(write_still=True)
print('BUILD COMPLETE',flush=True)
