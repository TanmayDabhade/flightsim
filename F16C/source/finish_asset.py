# Apply transforms, preserve UV maps, merge rigid subcomponents into practical mesh objects.
for ob in meshes:
 if not ob.data.uv_layers:
  bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob
  bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.uv.smart_project(island_margin=.02);bpy.ops.object.mode_set(mode='OBJECT')
# Armature with proper joint hierarchy, every mesh vertex rigidly assigned to one bone.
armdata=bpy.data.armatures.new('F16C_Rig');rig=bpy.data.objects.new('F16C_Rig',armdata);asset.objects.link(rig)
bpy.context.view_layer.objects.active=rig;rig.select_set(True);bpy.ops.object.mode_set(mode='EDIT')
for name,(head,parent) in bones.items():
 b=armdata.edit_bones.new(name);b.head=head;b.tail=Vector(head)+Vector((0,0,.3))
 if parent:b.parent=armdata.edit_bones[parent]
bpy.ops.object.mode_set(mode='OBJECT');rig.show_in_front=True;rig.display_type='WIRE'
rig['description']='F-16C reference-refined visual game asset; -X forward, +Z up, meters. Rigid skeletal rig.'
rig['loadout']='Four air-to-air missiles, two guided bombs, two wing tanks, centerline pod, targeting pod.'
rig['not_engineering_data']=True
merged=[]
groups={part:[o for o in meshes if o.get('part')==part] for part in bones}
for part,objs in groups.items():
 if not objs:continue
 bpy.ops.object.select_all(action='DESELECT')
 for o in objs:o.select_set(True)
 bpy.context.view_layer.objects.active=objs[0];bpy.ops.object.join();ob=objs[0];ob.name='F16C_'+part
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
 for pb in rig.pose.bones:pb.keyframe_insert('rotation_quaternion',frame=frame,group=pb.name)
def new_action(name):
 rig.animation_data_create();act=bpy.data.actions.new(name);rig.animation_data.action=act;reset_pose();return act
act=new_action('Gear_Retract');keyall(1)
for side,s in [('L',-1),('R',1)]:
 src=Vector((.82,s*.67,-.78));dst=Vector((1.14,s*.03,.66));dst.normalize();dst*=src.length
 q=src.rotation_difference(dst);qworld('Gear_Main_'+side,q)
 qworld('Wheel_Main_'+side,q.inverted()@Quaternion((1,0,0),s*pi/2))
 qworld('Door_Main_'+side,Quaternion((1,0,0),-s*pi/2))
src=Vector((-.30,0,-.795));dst=Vector((.77,0,.35));qworld('Gear_Nose',src.rotation_difference(dst))
qworld('Door_Nose',Quaternion((1,0,0),-pi/2));keyall(61)
act=new_action('Canopy_Open');keyall(1);qworld('Canopy',Quaternion((0,1,0),math.radians(40)));keyall(31)
act=new_action('Control_Surfaces');keyall(1)
for frame,sgn in [(16,1),(46,-1),(61,0)]:
 for side,s in [('L',-1),('R',1)]:
  qworld('Stabilator_'+side,Quaternion((0,1,0),sgn*.23))
  qworld('Flaperon_'+side,Quaternion((0,1,0),sgn*s*.22))
  qworld('Leading_Flap_'+side,Quaternion((0,1,0),sgn*.12))
 qworld('Rudder',Quaternion((0,0,1),sgn*.28));keyall(frame)
act=new_action('Speedbrakes_Open');keyall(1)
for side in ['L','R']:
 qworld('Airbrake_Upper_'+side,Quaternion((0,1,0),-.85))
 qworld('Airbrake_Lower_'+side,Quaternion((0,1,0),.85))
keyall(31)
for a in bpy.data.actions:
 a.use_fake_user=True
 for fc in a.fcurves:
  for k in fc.keyframe_points:k.interpolation='LINEAR'
rig.animation_data.action=None;reset_pose();scene.frame_set(1)
for name,loc in [('Socket_Exhaust',(6.98,0,1.8)),('Socket_Camera',(-2.8,0,2.98)),('Socket_Nose',(-6.70,0,1.62))]:
 ob=bpy.data.objects.new(name,None);asset.objects.link(ob);ob.location=loc;ob.parent=rig;ob.empty_display_size=.16

def select_asset():
 bpy.ops.object.select_all(action='DESELECT')
 for ob in asset.objects:ob.select_set(True)
 bpy.context.view_layer.objects.active=rig
for im in bpy.data.images:
 if im.source=='FILE':im.pack()
lodstats={}
if not DRAFT:
 select_asset()
 bpy.ops.export_scene.gltf(filepath=str(BASE/'F16C_Refined_LOD0.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,export_yup=True,export_extras=True,export_cameras=False,export_lights=False)
 bpy.ops.export_scene.fbx(filepath=str(BASE/'F16C_Refined_LOD0.fbx'),use_selection=True,object_types={'ARMATURE','MESH','EMPTY'},apply_unit_scale=True,apply_scale_options='FBX_SCALE_UNITS',axis_forward='-Z',axis_up='Y',add_leaf_bones=False,bake_anim=True,bake_anim_use_all_actions=True,bake_anim_use_nla_strips=False,path_mode='COPY',embed_textures=True)
 for level,ratio in [(1,.45),(2,.17)]:
  copies=[]
  for ob in merged:
   cp=ob.copy();cp.data=ob.data.copy();cp.animation_data_clear();asset.objects.link(cp);cp.parent=rig
   for mod in list(cp.modifiers):cp.modifiers.remove(mod)
   cp.name=ob.name+'_LOD'+str(level)
   if len(cp.data.polygons)>40:
    bpy.context.view_layer.objects.active=cp;dec=cp.modifiers.new('LOD reduction','DECIMATE');dec.ratio=ratio;dec.use_collapse_triangulate=True
    bpy.ops.object.modifier_apply(modifier=dec.name)
   arm=cp.modifiers.new('Rigid skeletal skin','ARMATURE');arm.object=rig;copies.append(cp)
  bpy.ops.object.select_all(action='DESELECT');rig.select_set(True)
  for cp in copies:cp.select_set(True)
  bpy.context.view_layer.objects.active=copies[0]
  bpy.ops.export_scene.gltf(filepath=str(BASE/('F16C_Refined_LOD%d.glb'%level)),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,export_yup=True,export_extras=True)
  lodstats['LOD'+str(level)+'_triangles']=sum(len(o.data.polygons) for o in copies)
  for cp in copies:bpy.data.objects.remove(cp,do_unlink=True)
# Basic collision meshes are not part of the rendered airframe.
if not DRAFT:
 proxycoll=bpy.data.collections.new('COLLISION_PROXIES');scene.collection.children.link(proxycoll)
 proxies=[]
 for name,loc,size in [('UCX_F16C_Fuselage',(-.15,0,1.8),(13.8,1.5,1.35)),('UCX_F16C_Wing_L',(1.7,-2.7,1.8),(3.9,4.2,.16)),('UCX_F16C_Wing_R',(1.7,2.7,1.8),(3.9,4.2,.16)),('UCX_F16C_Tail',(5.65,0,3.5),(3.0,.2,2.65))]:
  ob=box(name,loc,size,dark,bev=0)
  for col in list(ob.users_collection):col.objects.unlink(ob)
  proxycoll.objects.link(ob);proxies.append(ob)
 bpy.ops.object.select_all(action='DESELECT')
 for ob in proxies:ob.select_set(True)
 bpy.ops.export_scene.gltf(filepath=str(BASE/'F16C_Refined_Collision.glb'),export_format='GLB',use_selection=True,export_animations=False)
 proxycoll.hide_render=True;proxycoll.hide_viewport=True
# Studio used for actual-mesh previews; excluded from the game exports.
studio=bpy.data.collections.new('PREVIEW_STUDIO');scene.collection.children.link(studio)
def stage(ob):
 for c in list(ob.users_collection):c.objects.unlink(ob)
 studio.objects.link(ob);return ob
bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.012));floor=stage(bpy.context.object);floor.name='Preview floor';floor.data.materials.append(material('Studio floor',(.04,.052,.065),.05,.7))
def area(name,loc,power,size,color):
 data=bpy.data.lights.new(name,'AREA');data.energy=power;data.shape='DISK';data.size=size;data.color=color
 ob=bpy.data.objects.new(name,data);studio.objects.link(ob);ob.location=loc;ob.rotation_euler=(Vector((0,0,1.5))-ob.location).to_track_quat('-Z','Y').to_euler()
area('Key softbox',(-5,-7,13),2300,9,(.92,.96,1))
area('Rim',(4,7,10),2700,8,(1,.91,.8))
area('Front fill',(-9,5,5),1200,7,(.85,.91,1))
area('Low fill',(-6,-9,3.7),650,6,(.90,.94,1))
scene.world.color=(.13,.13,.13)
scene.render.engine='CYCLES';scene.cycles.device='CPU';scene.cycles.samples=24 if DRAFT else 96;scene.cycles.use_denoising=False
scene.render.resolution_x=1100 if DRAFT else 1800;scene.render.resolution_y=700 if DRAFT else 1100;scene.render.resolution_percentage=100
scene.view_settings.view_transform='AgX';scene.view_settings.look='AgX - Medium High Contrast'
scene.render.image_settings.file_format='PNG';scene.render.film_transparent=False
camera=bpy.data.cameras.new('Asset Camera');cam=bpy.data.objects.new('Asset Camera',camera);studio.objects.link(cam);scene.camera=cam
cam.location=(-15,-18,10);target=Vector((-.1,0,1.9));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler();camera.type='ORTHO';camera.ortho_scale=18.4
select_asset();scene.frame_start=1;scene.frame_end=61
for screenob in bpy.data.screens:
 for ar in screenob.areas:
  if ar.type=='VIEW_3D':
   ar.spaces.active.region_3d.view_distance=19;ar.spaces.active.region_3d.view_location=(0,0,2);ar.spaces.active.clip_end=500
stats={'asset':'F16C reference-refined visual game asset v2','units':'meters','blender_axis':'-X forward, +Z up','LOD0_triangles':sum(len(o.data.polygons) for o in merged),'LOD0_mesh_objects':len(merged),'bones':len(bones),'material_count':len({m.name for o in merged for m in o.data.materials}),'animations':['Gear_Retract','Canopy_Open','Control_Surfaces','Speedbrakes_Open'],**lodstats}
(BASE/'asset_stats.json').write_text(json.dumps(stats,indent=2));print('ASSET_STATS',stats,flush=True)
bpy.ops.wm.save_as_mainfile(filepath=str(BASE/'F16C_Refined.blend'),compress=True)
scene.render.filepath=str(PREV/('Draft_Hero.png' if DRAFT else 'F16C_Refined_Hero.png'));bpy.ops.render.render(write_still=True)
if DRAFT:
 scene.cycles.samples=16
 cam.location=(0,-24,2.4);cam.rotation_euler=(Vector((0,0,2.4))-cam.location).to_track_quat('-Z','Y').to_euler();camera.ortho_scale=17
 scene.render.filepath=str(PREV/'Draft_Side.png');bpy.ops.render.render(write_still=True)
 cam.location=(0,0,24);cam.rotation_euler=(0,0,0);camera.ortho_scale=18
 scene.render.filepath=str(PREV/'Draft_Top.png');bpy.ops.render.render(write_still=True)
else:
 cam.location=(12,-17,8);cam.rotation_euler=(Vector((.4,0,2))-cam.location).to_track_quat('-Z','Y').to_euler();camera.ortho_scale=18.6
 scene.render.filepath=str(PREV/'F16C_Refined_Rear.png');bpy.ops.render.render(write_still=True)
print('BUILD COMPLETE',flush=True)
