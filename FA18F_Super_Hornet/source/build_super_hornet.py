"""Procedural F/A-18F Super Hornet visual game asset. Run with Blender 4.3+.
blender --background --python source/build_super_hornet.py
All measurements are visual approximations in metres, not engineering drawings.
"""
import bpy, bmesh, math, json, os, sys
from mathutils import Vector, Quaternion
from pathlib import Path
from math import sin,cos,pi,sqrt
BASE=Path(__file__).resolve().parents[1]
TEX=BASE/'textures'; PREV=BASE/'previews'
for p in [TEX,PREV]:p.mkdir(exist_ok=True)
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
for d in list(bpy.data.materials):bpy.data.materials.remove(d)
scene=bpy.context.scene
scene.unit_settings.system='METRIC';scene.unit_settings.scale_length=1.0
scene.render.fps=30
asset=bpy.data.collections.new('FA18F_GAME_ASSET');scene.collection.children.link(asset)
rigparts={}; meshes=[]
DRAFT='--draft' in sys.argv

def material(name,color,metal=0,rough=.5,tex=None,alpha=1,emission=0):
 m=bpy.data.materials.new(name);m.use_nodes=True;m.diffuse_color=(*color,alpha)
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,alpha)
 p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough;p.inputs['Alpha'].default_value=alpha
 if alpha<1:
  m.surface_render_method='DITHERED';m.use_transparency_overlap=False
  p.inputs['Transmission Weight'].default_value=.25;p.inputs['IOR'].default_value=1.45
 if emission:
  p.inputs['Emission Color'].default_value=(*color,1);p.inputs['Emission Strength'].default_value=emission
 if tex:
  for kind,sock in [('BaseColor','Base Color'),('Roughness','Roughness'),('Normal','Normal')]:
   n=m.node_tree.nodes.new('ShaderNodeTexImage');n.image=bpy.data.images.load(str(TEX/(tex+'_'+kind+'.png')),check_existing=True)
   n.label=kind
   if kind!='BaseColor':n.image.colorspace_settings.name='Non-Color'
   if kind=='Normal':
    nm=m.node_tree.nodes.new('ShaderNodeNormalMap');nm.inputs['Strength'].default_value=.5
    m.node_tree.links.new(n.outputs['Color'],nm.inputs['Color']);m.node_tree.links.new(nm.outputs['Normal'],p.inputs['Normal'])
   else:m.node_tree.links.new(n.outputs['Color'],p.inputs[sock])
 return m
paint=material('Airframe • PBR',(.36,.41,.46),.18,.64,'Fuselage')
enginepaint=material('Engine casing • PBR',(.36,.41,.46),.18,.64,'AirframePlain')
wingmat=material('Flying surfaces • PBR',(.34,.39,.45),.18,.64,'Wings')
tailmat=material('Tail • US Navy markings',(.36,.42,.48),.18,.64,'Tail')
storemat=material('Fuel tanks and stores • PBR',(.53,.58,.62),.12,.6,'Stores')
radome=material('Radome composite',(.31,.34,.37),.03,.63)
metal=material('Brushed alloy',(.44,.47,.48),.85,.29)
chrome=material('Hydraulic chrome',(.65,.69,.71),.93,.16)
nozzle=material('Nozzle titanium',(.10,.105,.105),.85,.38)
dark=material('Dark mechanical metal',(.055,.064,.07),.55,.45)
black=material('Rubber and nonreflective trim',(.018,.023,.028),.02,.87)
white=material('Landing gear enamel',(.58,.60,.60),.20,.48)
olive=material('Ordnance olive drab',(.19,.22,.12),.1,.66)
yellow=material('Safety yellow',(.72,.52,.095),.05,.55)
brown=material('Rocket motor band',(.23,.105,.055),.05,.6)
red=material('Port navigation',(.55,.012,.006),.2,.25,emission=1.3)
green=material('Starboard navigation',(.01,.45,.16),.2,.25,emission=1.3)
glass=material('Canopy tinted glass',(.14,.18,.19),.12,.13,alpha=.38)
screen=material('Cockpit displays',(.01,.11,.065),.15,.2,emission=.45)
seatmat=material('Seat upholstery',(.13,.15,.1),0,.95)

def reg(obj,mat,part='Root',smooth=True):
 for c in list(obj.users_collection):c.objects.unlink(obj)
 asset.objects.link(obj)
 if mat:obj.data.materials.append(mat)
 if obj.type=='MESH':
  for f in obj.data.polygons:f.use_smooth=smooth
  obj['part']=part;meshes.append(obj)
 return obj

def mesh(name,verts,faces,mat=paint,part='Root',uv=None,smooth=True):
 me=bpy.data.meshes.new(name);me.from_pydata(verts,[],faces);me.update()
 ob=bpy.data.objects.new(name,me);asset.objects.link(ob)
 if mat:me.materials.append(mat)
 for p in me.polygons:p.use_smooth=smooth
 ob['part']=part;meshes.append(ob)
 if uv is not None:
  layer=me.uv_layers.new(name='UVMap')
  for p in me.polygons:
   for li in p.loop_indices:layer.data[li].uv=uv[me.loops[li].vertex_index]
 bm=bmesh.new();bm.from_mesh(me);bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces));bm.to_mesh(me);bm.free()
 return ob

def apply(ob):
 bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob
 bpy.ops.object.transform_apply(location=False,rotation=True,scale=True)

def box(name,loc,size,mat,part='Root',bev=.02):
 bpy.ops.mesh.primitive_cube_add(size=1,location=loc);ob=reg(bpy.context.object,mat,part,False);ob.name=name;ob.dimensions=size;apply(ob)
 if bev:
  mod=ob.modifiers.new('Edge bevel','BEVEL');mod.width=bev;mod.segments=2
  bpy.context.view_layer.objects.active=ob;bpy.ops.object.modifier_apply(modifier=mod.name)
  n=ob.modifiers.new('Weighted normals','WEIGHTED_NORMAL');bpy.ops.object.modifier_apply(modifier=n.name)
 return ob

def cyl(name,a,b,r,mat,part='Root',r2=None,n=20):
 a=Vector(a);b=Vector(b);d=b-a
 if r2 is None:
  bpy.ops.mesh.primitive_cylinder_add(vertices=n,radius=r,depth=d.length,location=(a+b)/2)
 else:bpy.ops.mesh.primitive_cone_add(vertices=n,radius1=r,radius2=r2,depth=d.length,location=(a+b)/2)
 ob=reg(bpy.context.object,mat,part);ob.name=name;ob.rotation_euler=d.to_track_quat('Z','Y').to_euler();apply(ob)
 return ob

def sphere(name,loc,scale,mat,part='Root',segments=24,rings=12):
 bpy.ops.mesh.primitive_uv_sphere_add(segments=segments,ring_count=rings,location=loc);ob=reg(bpy.context.object,mat,part);ob.name=name;ob.scale=scale;apply(ob);return ob

def tube(name,pts,r,mat,part='Root'):
 # Polyline tube; small enough for hydraulic hoses / canopy framing.
 verts=[];faces=[];N=8
 for i,p in enumerate(pts):
  tangent=Vector(pts[min(i+1,len(pts)-1)])-Vector(pts[max(i-1,0)])
  tangent.normalize();aux=Vector((0,0,1)) if abs(tangent.z)<.8 else Vector((0,1,0))
  a=tangent.cross(aux).normalized();b=tangent.cross(a).normalized()
  for j in range(N):verts.append(tuple(Vector(p)+r*(a*cos(j*2*pi/N)+b*sin(j*2*pi/N))))
 for i in range(len(pts)-1):
  for j in range(N):faces.append((i*N+j,i*N+(j+1)%N,(i+1)*N+(j+1)%N,(i+1)*N+j))
 return mesh(name,verts,faces,mat,part)

def loft(name,sections,mat=paint,part='Root',n=48,cap=True,skip_cockpit=False,uvrange=None):
 # sections: x, half-width, half-height, center z, center y
 verts=[];faces=[];uv=[]
 xmin=sections[0][0];xmax=sections[-1][0]
 if uvrange:xmin,xmax=uvrange
 for x,ry,rz,z,y in sections:
  for j in range(n+1):
   ang=j*2*pi/n;verts.append((x,y+ry*sin(ang),z+rz*cos(ang)));uv.append(((x-xmin)/(xmax-xmin),j/n))
 for i in range(len(sections)-1):
  for j in range(n):
   a=i*(n+1)+j;faces.append((a,a+1,a+n+2,a+n+1))
 if cap:
  faces.extend([tuple(range(n-1,-1,-1)),tuple((len(sections)-1)*(n+1)+j for j in range(n))])
 return mesh(name,verts,faces,mat,part,uv)

# Monotone cubic interpolation avoids the pinching of a simple ring loft.
def interp(table,x,col=1):
 if x<=table[0][0]:return table[0][col]
 if x>=table[-1][0]:return table[-1][col]
 for i in range(len(table)-1):
  xa,xb=table[i][0],table[i+1][0]
  if xa<=x<=xb:
   ya,yb=table[i][col],table[i+1][col];dx=xb-xa;t=(x-xa)/dx;delta=(yb-ya)/dx
   da=(ya-table[i-1][col])/(xa-table[i-1][0]) if i else delta
   db=(table[i+2][col]-yb)/(table[i+2][0]-xb) if i+2<len(table) else delta
   ma=2*da*delta/(da+delta) if da*delta>0 else 0
   mb=2*db*delta/(db+delta) if db*delta>0 else 0
   return (2*t**3-3*t*t+1)*ya+(t**3-2*t*t+t)*dx*ma+(-2*t**3+3*t*t)*yb+(t**3-t*t)*dx*mb

def slab(name,outline,thick,mat=paint,part='Root',axis='Z',uvfn=None):
 axisidx={'X':0,'Y':1,'Z':2}[axis];vs=[];uv=[]
 for s in [-1,1]:
  for p in outline:
   q=list(p);q[axisidx]+=s*thick*.5;vs.append(q)
   uv.append(uvfn(q,s) if uvfn else (q[0]/15+.5,q[1]/10+.5))
 n=len(outline);fs=[tuple(range(n-1,-1,-1)),tuple(range(n,n*2))]
 for i in range(n):fs.append((i,(i+1)%n,(i+1)%n+n,i+n))
 return mesh(name,vs,fs,mat,part,uv,False)


# Shared rigid hierarchy. -X forward, +Y starboard, +Z up; metres.
bones={'Root':((0,0,2),None),'Canopy':((-1.58,0,2.65),'Root'),
       'Gear_Nose':((-4.25,0,1.67),'Root'),'Tailhook':((6.30,0,1.38),'Root'),
       'Refuel_Probe':((-3.72,.66,2.43),'Root')}
for side,s in [('L',-1),('R',1)]:
 bones['Wing_Fold_'+side]=((3.0,s*4.66,2.15),'Root')
 bones['Slat_Inner_'+side]=((1.15,s*3.0,2.17),'Root')
 bones['Slat_Outer_'+side]=((2.65,s*5.7,2.15),'Wing_Fold_'+side)
 bones['Flap_'+side]=((3.50,s*3.0,2.17),'Root')
 bones['Aileron_'+side]=((3.93,s*5.7,2.15),'Wing_Fold_'+side)
 bones['Stabilator_'+side]=((6.85,s*1.15,2.00),'Root')
 bones['Rudder_'+side]=((6.67,s*1.48,3.3),'Root')
 bones['Gear_Main_'+side]=((1.85,s*1.03,1.43),'Root')
 bones['Wheel_Main_'+side]=((2.42,s*1.86,.40),'Gear_Main_'+side)
 bones['Wheel_Nose_'+side]=((-4.50,s*.185,.28),'Gear_Nose')
 bones['Door_Main_'+side]=((2.0,s*1.30,1.46),'Root')
 bones['Door_Nose_'+side]=((-4.7,s*.34,1.67),'Root')
 for station,y,x,z,parent in [('Tip',6.81,3.33,2.14,'Wing_Fold_'+side),('Outer',5.26,2.42,1.65,'Root'),('Bomb',3.72,1.42,1.32,'Root'),('Tank',2.52,.95,1.18,'Root')]:
  bones['Store_'+station+'_'+side]=((x,s*y,z),parent)
bones['Store_Center']=((.75,0,.95),'Root')
bones['Store_Cheek_R']=((.25,1.49,1.12),'Root')
bones['ATFLIR_Pod']=((-.10,-1.50,1.05),'Root')

# Smooth forward fuselage with an open cockpit rim and broad, blended midbody.
profile=[(-9.155,.005,.005,1.98,.004,.004),(-8.8,.16,.16,2.00,.13,.11),(-8.1,.34,.34,2.06,.27,.25),(-7.4,.47,.47,2.12,.35,.33),(-6.8,.56,.56,2.15,.43,.40),(-6.0,.59,.59,2.17,.48,.47),(-5.1,.61,.63,2.17,.51,.50),(-4.0,.63,.71,2.18,.55,.52),(-2.8,.66,.84,2.16,.58,.55),(-1.6,.72,1.30,2.13,.58,.60),(-.5,.78,1.65,2.10,.55,.66),(1,.86,1.77,2.10,.50,.71),(3,.87,1.75,2.10,.44,.70),(5,.72,1.62,2.08,.40,.61),(6.5,.49,1.19,2.04,.31,.42),(7.25,.25,.55,2.04,.22,.21),(8.155,.015,.02,2.04,.04,.04)]
canw=[(-6.05,0),(-5.85,.24),(-5.3,.43),(-4.85,.50),(-4.1,.56),(-3.3,.56),(-2.35,.48),(-1.85,.31),(-1.58,0)]
canz=[(-6.05,2.65),(-5.85,2.80),(-5.3,3.10),(-4.85,3.22),(-4.1,3.28),(-3.3,3.30),(-2.35,3.18),(-1.85,2.98),(-1.58,2.71)]
def surf(x,a):
 r,o,z,t,b=[interp(profile,x,c) for c in range(1,6)];si,co=sin(a),cos(a)
 return (x,r*si+(o-r)*si*math.exp(-(co/.36)**2),z+(t if co>=0 else b)*co)
def surface_angle(x,y):
 lo=0;hi=pi/2
 for _ in range(28):
  mid=(lo+hi)/2
  if surf(x,mid)[1]<y:lo=mid
  else:hi=mid
 return (lo+hi)/2
def opening(x):return surface_angle(x,interp(canw,x)) if -6.05<x<-1.58 else 0
vs=[];uv=[];fs=[];N=72
xs=sorted(set([-9.155+i*17.31/128 for i in range(129)]+[-6.8,-6.05,-1.58]))
for x in xs:
 cut=opening(x)
 for j in range(N+1):
  a=cut+(2*pi-2*cut)*j/N;vs.append(surf(x,a));uv.append(((x+9.155)/17.31,a/(2*pi)))
for i in range(len(xs)-1):
 for j in range(N):
  a=i*(N+1)+j;fs.append((a,a+1,a+N+2,a+N+1))
body=mesh('Blended central airframe',vs,fs,paint,uv=uv);body.data.materials.append(radome)
for p in body.data.polygons:
 if sum(body.data.vertices[v].co.x for v in p.vertices)/len(p.vertices)<-6.8:p.material_index=1
tube('Radome separation seal',[surf(-6.80,2*pi*j/96) for j in range(97)],.005,dark)
# Nose details: flush cannon trough and the distinctive IFF fairing.
sphere('Dorsal cannon trough',(-7.16,0,2.49),(.26,.105,.022),dark,segments=24,rings=8)
for y in [-.046,0,.046]:cyl('Gun aperture',(-7.26,y,2.49),(-7.19,y,2.50),.016,black,n=8)
slab('IFF pizza-box fairing',[(-6.88,-.19,2.57),(-6.88,.19,2.57),(-6.40,.23,2.65),(-6.40,-.23,2.65)],.035,storemat)
for s in [-1,1]:
 p=surf(-6.75,s*1.26)
 cyl('AOA sensor base',p,(p[0],p[1]+s*.04,p[2]),.025,metal,n=12)
 slab('AOA vane',[(p[0]-.07,p[1]+s*.04,p[2]),(p[0]+.06,p[1]+s*.16,p[2]),(p[0]+.12,p[1]+s*.04,p[2])],.008,metal)
 cyl('Pitot tube',(-6.1,s*.61,2.06),(-6.75,s*.68,2.08),.012,metal,r2=.004,n=10)

# Large curved leading-edge root extensions, flowing into the wing shoulder.
lex=[(-5.18,.59),(-4.65,.79),(-3.80,1.14),(-2.80,1.52),(-1.65,1.83),(-.65,1.95),(.45,1.91),(1.35,1.72)]
for side,s in [('L',-1),('R',1)]:
 vs=[];uv=[];fs=[];NX=54;NY=8
 for lower in [False,True]:
  for i in range(NX+1):
   x=lex[0][0]+(lex[-1][0]-lex[0][0])*i/NX;outer=interp(lex,x);inner=min(outer-.005,interp(profile,x,1)*.76)
   zr=surf(x,surface_angle(x,inner))[2]-.05;ze=2.24-.018*(x+1)+.06*max(0,min(1,(x-.3)/1.05))
   for j in range(NY+1):
    t=j/NY;y=inner+(outer-inner)*t;z=ze+(zr-ze)*(1-t)**1.6
    if lower:z-=.018+.065*(1-t)
    vs.append((x,s*y,z));uv.append(((x+9.155)/17.31,.13 if s>0 else .87))
 n=(NX+1)*(NY+1)
 for k in range(2):
  for i in range(NX):
   for j in range(NY):
    a=k*n+i*(NY+1)+j;fs.append((a,a+1,a+NY+2,a+NY+1))
 for i in range(NX):
  for j in [0,NY]:
   a=i*(NY+1)+j;b=(i+1)*(NY+1)+j;fs.append((a,b,b+n,a+n))
 mesh('Blended LEX '+side,vs,fs,paint,uv=uv)

# Twin lower fuselage engine bays. Both taper into separate circular nozzle collars.
for side,s in [('L',-1),('R',1)]:
 p=[(-.9,.63,.57,1.83,s*.88),(.6,.72,.64,1.85,s*.83),(2.8,.72,.65,1.85,s*.79),(4.8,.67,.62,1.85,s*.74),(6.7,.60,.58,1.85,s*.70),(7.60,.55,.53,1.85,s*.69)]
 rows=[]
 for i in range(55):
  x=-.9+8.5*i/54;rows.append(tuple([x]+[interp(p,x,c) for c in range(1,5)]))
 eng=loft('Engine bay '+side,rows,enginepaint,n=40,uvrange=(-9.155,8.155))
 # Keep the upper engine surfaces beneath the blended dorsal skin until the aft split.
 for v in eng.data.vertices:
  x,y,z=v.co
  if z>1.85 and x<6.8 and abs(y)<interp(profile,x,2):
   top=surf(x,surface_angle(x,abs(y)))[2]-.018
   weight=max(0,min(1,(6.8-x)/2.1))
   if z>top:v.co.z=z*(1-weight)+top*weight
 # Squared caret intake with slanted outer lip; open duct provides real depth.
 outline=[(-1.66,s*.72,2.22),(-1.47,s*1.68,2.08),(-1.47,s*1.46,1.30),(-1.66,s*.66,1.35)]
 center=Vector(tuple(sum(p[i] for p in outline)/4 for i in range(3)))
 vs=[];fs=[]
 for ring in range(4):
  for p in outline:
   q=Vector(p)
   if ring==1:q=center+(q-center)*.88;q.x-=.015
   elif ring==2:q=center+(q-center)*.86;q.x+=.32
   elif ring==3:q=center+(q-center)*.75;q.x+=2.10;q.y-=s*.12
   vs.append(tuple(q))
 for i in range(3):
  for j in range(4):a=i*4+j;fs.append((a,i*4+(j+1)%4,(i+1)*4+(j+1)%4,a+4))
 ob=mesh('Caret inlet lip and duct '+side,vs,fs,storemat,smooth=False);ob.data.materials.append(dark)
 for p in ob.data.polygons:
  if p.index>=4:p.material_index=1
 mesh('Intake depth '+side,vs[-4:],[(0,1,2,3)],black,smooth=False)
 # Exterior intake shell joining lip to the enlarged engine bay.
 back=[(.8,s*.72,2.23),(.8,s*1.57,2.13),(.8,s*1.45,1.25),(.8,s*.57,1.26)]
 shell=mesh('Inlet exterior '+side,outline+back,[(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)],storemat,smooth=False)
 # Small boundary-layer splitter on inboard intake wall.
 slab('Intake splitter '+side,[(-1.86,s*.67,2.20),(-1.86,s*.61,1.40),(-.78,s*.60,1.38),(-.78,s*.67,2.20)],.025,storemat,axis='Y')

# Thin wings with distinct leading-edge flaps, inner flaps, ailerons and fold joints.
def wing_y(y):
 t=(y-1.58)/(6.70-1.58);le=-.12+2.76*t;te=4.70-.33*t
 # Small dogtooth at the fold in the leading edge.
 if y>4.66:le-=.11
 return le,te

def wing_patch(name,s,y0,y1,c0,c1,part,ny=16,nc=9):
 vs=[];uv=[];fs=[]
 for sg in [1,-1]:
  for i in range(ny+1):
   y=y0+(y1-y0)*i/ny;le,te=wing_y(y);ch=te-le
   for j in range(nc+1):
    hinge=3.50+(y-1.58)/(6.70-1.58)*.48
    lo=(hinge-le)/ch if c0=='hinge' else c0;hi=(hinge-le)/ch if c1=='hinge' else c1;f=lo+(hi-lo)*j/nc
    x=le+ch*f;ht=5*.037*ch*(.2969*sqrt(max(0,f))-.126*f-.3516*f*f+.2843*f**3-.1036*f**4)
    z=2.19-.008*(y-1.58)+sg*max(.0015,ht)
    vs.append((x,s*y,z));uv.append(((x+.5)/6*.5+(.5 if s>0 else 0),y/7*.5+(.5 if sg>0 else 0)))
 n=(ny+1)*(nc+1)
 for k in range(2):
  for i in range(ny):
   for j in range(nc):
    a=k*n+i*(nc+1)+j;fs.append((a,a+1,a+nc+2,a+nc+1))
 for i in range(ny):
  for j in [0,nc]:
   a=i*(nc+1)+j;b=(i+1)*(nc+1)+j;fs.append((a,b,b+n,a+n))
 for i in [0,ny]:
  for j in range(nc):
   a=i*(nc+1)+j;fs.append((a,a+1,a+1+n,a+n))
 return mesh(name,vs,fs,wingmat,part,uv)
for side,s in [('L',-1),('R',1)]:
 for label,ya,yb,root in [('Inner',1.58,4.652,'Root'),('Outer',4.668,6.70,'Wing_Fold_'+side)]:
  wing_patch('Wing '+label+' '+side,s,ya,yb,.18,'hinge',root)
  wing_patch('Leading flap '+label+' '+side,s,ya,yb,0,.178,'Slat_'+label+'_'+side,nc=5)
  wing_patch('Trailing surface '+label+' '+side,s,ya,yb,'hinge',1,('Flap_' if label=='Inner' else 'Aileron_')+side,nc=5)
 # Exposed fold fittings and slender launch rail.
 for x in [1.73,2.95,4.12]:cyl('Fold hinge '+side,(x,s*4.64,2.19),(x+.14,s*4.64,2.19),.026,metal,n=12)
 box('Tip launch rail '+side,(3.48,s*6.735,2.145),(1.94,.15,.11),storemat,'Wing_Fold_'+side,bev=.028)
 sphere('Tip nav light '+side,(2.65,s*6.81,2.14),(.08,.025,.025),red if s<0 else green,'Wing_Fold_'+side,segments=16,rings=8)
 for y in [5.2,5.85,6.5]:cyl('Wing static wick',(4.45,s*y,2.15),(4.64,s*y,2.15),.005,dark,'Wing_Fold_'+side,n=6)
 # Broad swept stabilators, five-sided clipped tips.
 outline=[(5.34,s*1.16,2.0),(7.53,s*3.75,1.98),(8.72,s*3.75,1.98),(9.155,s*3.34,1.98),(8.62,s*1.10,2.0)]
 def huv(p,sg):return (((p[0]-4.1)/6)*.5+(.5 if s>0 else 0),abs(p[1])/7*.5+(.5 if sg>0 else 0))
 slab('Stabilator '+side,outline,.055,wingmat,'Stabilator_'+side,uvfn=huv)
 cyl('Stabilator pivot',(6.85,s*1.0,2.0),(6.85,s*1.45,2.0),.08,metal,'Stabilator_'+side,n=16)
 for y in [2.3,2.9,3.45]:cyl('Tail static wick',(8.9,s*y,1.99),(9.07,s*y,1.99),.006,dark,'Stabilator_'+side,n=6)

# Twin outward-canted vertical tails. Rudders follow the same cant as the fixed fins.
def finpt(x,z,s):return (x,s*(1.10+.365*(z-2.38)),z)
def finuv(p,sg):return ((p[0]-3.2)/5.4,(p[2]-2.25)/2.63)
for side,s in [('L',-1),('R',1)]:
 pts=[finpt(x,z,s) for x,z in [(3.62,2.38),(6.00,4.88),(6.91,4.88),(6.40,2.38)]]
 slab('Canted fin '+side,pts,.085,tailmat,axis='Y',uvfn=finuv)
 pts=[finpt(x,z,s) for x,z in [(6.42,2.4),(6.93,4.86),(7.32,4.86),(7.23,2.4)]]
 slab('Rudder '+side,pts,.06,tailmat,'Rudder_'+side,axis='Y',uvfn=finuv)
 pts=[finpt(x,z,s) for x,z in [(2.70,2.35),(3.67,2.75),(4.45,2.78),(6.9,2.36)]]
 slab('Fin root fillet '+side,pts,.12,enginepaint,axis='Y',uvfn=lambda p,sg:((p[0]+9.155)/17.31,0.02))
 for z in [4.55,4.7,4.83]:
  p=finpt(7.25,z,s);cyl('Tail fin static wick',p,(p[0]+.23,p[1],p[2]),.006,dark,'Rudder_'+side,n=6)
 # Tail receiver fairings and formation lights.
 p=finpt(6.85,4.82,s);cyl('Tail RWR fairing',(p[0]-.10,p[1],p[2]),(p[0]+.44,p[1],p[2]),.034,storemat,n=12)
 p=finpt(6.72,3.0,s);cyl('Fin formation strip',(p[0],p[1]+s*.055,p[2]),(p[0]+.36,p[1]+s*.055,p[2]),.012,seatmat,n=8)

# Twin F414-style nozzles, individual external feathers, deep exhaust tunnels.
for side,s in [('L',-1),('R',1)]:
 cy=s*.69;cz=1.85
 loft('Nozzle collar '+side,[(7.50,.55,.53,cz,cy),(7.77,.54,.52,cz,cy)],metal,n=48,cap=False)
 for j in range(18):
  a0=j*2*pi/18+.009;a1=(j+1)*2*pi/18-.009;vs=[]
  for x,r in [(7.75,.535),(8.05,.510),(8.53,.425)]:
   for a in [a0,(a0+a1)/2,a1]:vs.append((x,cy+r*sin(a),cz+r*cos(a)))
  mesh('Exhaust petal '+side,vs,[(0,1,4,3),(1,2,5,4),(3,4,7,6),(4,5,8,7)],nozzle,smooth=False)
  tube('Petal edge',[(7.77,cy+.539*sin(a0),cz+.539*cos(a0)),(8.51,cy+.429*sin(a0),cz+.429*cos(a0))],.005,metal)
 loft('Exhaust tunnel '+side,[(7.35,.36,.36,cz,cy),(8.51,.411,.411,cz,cy)],dark,n=40,cap=False)
 loft('Exhaust shadow '+side,[(7.31,.36,.36,cz,cy),(7.33,.36,.36,cz,cy)],black,n=40)
 for j in range(12):
  a=j*pi/6;cyl('Turbine hint',(7.36,cy+.09*sin(a),cz+.09*cos(a)),(7.36,cy+.32*sin(a+.15),cz+.32*cos(a+.15)),.01,nozzle,n=6)
# Arrestor hook and dorsal antennas.
cyl('Arresting hook shaft',(6.30,0,1.38),(8.73,0,1.30),.038,white,'Tailhook',n=16)
for x in [6.8,7.25,7.7,8.15]:cyl('Hook band',(x,0,1.364-(x-6.3)*.033),(x+.17,0,1.364-(x+.17-6.3)*.033),.039,dark,'Tailhook',n=16)
tube('Hook shoe',[(8.66,0,1.30),(8.86,0,1.23),(8.94,0,1.29)],.058,metal,'Tailhook')
for x in [1.6,3.2]:slab('Dorsal blade',[(x,0,2.60),(x+.38,0,2.58),(x+.32,0,2.88),(x+.16,0,2.90)],.025,storemat,axis='Y')
sphere('Dorsal GPS dome',(.5,0,2.60),(.22,.16,.045),radome,segments=20,rings=8)
for s in [-1,1]:
 for x in [4.65,5.20]:
  for k in range(6):box('Cooling louvre',(x+k*.055,s*.50,2.47),(.025,.23,.009),dark,bev=0)

# Tandem cockpit: fixed windscreen, one lifting canopy, front and rear seats.
def canopy_pt(x,q):
 w=interp(canw,x);base=surf(x,opening(x))[2];crown=interp(canz,x)
 return (x,w*cos(q),base+max(0,crown-base)*sin(q))
for label,xa,xb,part in [('Windscreen',-6.05,-4.85,'Root'),('Tandem canopy',-4.85,-1.58,'Canopy')]:
 vs=[];fs=[];uv=[];NX=36;NQ=32
 for i in range(NX+1):
  x=xa+(xb-xa)*i/NX
  for j in range(NQ+1):vs.append(canopy_pt(x,pi*j/NQ));uv.append((i/NX,j/NQ))
 for i in range(NX):
  for j in range(NQ):a=i*(NQ+1)+j;fs.append((a,a+1,a+NQ+2,a+NQ+1))
 mesh(label,vs,fs,glass,part,uv)
 for q in [0,pi]:tube(label+' lower sill',[canopy_pt(xa+(xb-xa)*i/48,q) for i in range(49)],.022,radome,part)
for x,part,r in [(-4.85,'Root',.026),(-3.34,'Canopy',.019),(-1.86,'Canopy',.022)]:tube('Canopy arch',[canopy_pt(x,pi*j/40) for j in range(41)],r,storemat,part)
box('Cockpit tub',(-3.60,0,2.24),(4.2,.90,.14),black,bev=.05)
for idx,cx in enumerate([-4.14,-2.67]):
 box('Seat pan '+str(idx),(cx,0,2.49),(.56,.47,.13),seatmat,bev=.04)
 back=box('Seat shell '+str(idx),(cx+.25,0,2.80),(.16,.48,.66),dark,bev=.04);back.rotation_euler.y=.22
 back=box('Seat cushion '+str(idx),(cx+.15,0,2.79),(.12,.39,.43),seatmat,bev=.035);back.rotation_euler.y=.22
 box('Seat head box '+str(idx),(cx+.31,0,3.10),(.23,.33,.19),black,bev=.035)
 for s in [-1,1]:
  box('Console',(cx-.36,s*.34,2.49),(.87,.17,.14),dark,bev=.02)
  cyl('Seat rail',(cx+.18,s*.24,2.40),(cx+.34,s*.24,3.19),.019,metal,n=12)
  tube('Seat harness',[(cx+.16,s*.13,3.01),(cx+.05,s*.17,2.76),(cx-.18,s*.15,2.57)],.014,seatmat)
  for k in range(5):box('Console switch',(cx-.68+k*.12,s*.34,2.57),(.022,.025,.014),white,bev=0)
 px=cx-.78
 box('Instrument coaming',(px,0,2.72),(.30,.77,.16),black,bev=.05)
 box('Instrument panel',(px+.13,0,2.59),(.04,.74,.31),dark,bev=.02)
 for yy in [-.25,0,.25]:
  box('MFD bezel',(px+.154,yy,2.62),(.012,.20,.18),black,bev=.005)
  box('MFD screen',(px+.164,yy,2.62),(.006,.16,.14),screen,bev=0)
  for k in range(3):box('MFD button',(px+.17,yy-.065+k*.065,2.52),(.006,.015,.014),white,bev=0)
 cyl('Centre control stick',(cx-.25,0,2.48),(cx-.30,0,2.73),.021,black,n=12)
box('HUD pedestal',(-5.05,0,2.87),(.24,.23,.08),dark,bev=.01)
hud=box('HUD combiner',(-5.06,0,2.99),(.015,.24,.18),glass,bev=.005);hud.rotation_euler.y=-.22
# Retractable starboard refueling probe and shallow exterior cover.
bones['Refuel_Probe']=((-3.30,.62,2.43),'Root')
tube('Refueling probe',[(-3.30,.62,2.43),(-3.55,.65,2.45),(-4.55,.65,2.46),(-4.80,.64,2.51)],.034,metal,'Refuel_Probe')
cyl('Probe coupling',(-4.80,.64,2.51),(-4.96,.64,2.51),.052,dark,'Refuel_Probe',n=16)
slab('Probe bay cover',[(-4.65,.62,2.37),(-4.65,.67,2.51),(-3.22,.67,2.47),(-3.22,.62,2.35)],.018,storemat)

def wheel(name,center,r,width,part):
 x,y,z=center
 # Tyre barrel profile around axle Y.
 vs=[];fs=[];uv=[];N=40
 prof=[(-width*.5,r*.64),(-width*.54,r*.82),(-width*.4,r*.97),(0,r),(width*.4,r*.97),(width*.54,r*.82),(width*.5,r*.64)]
 for i,(yy,rr) in enumerate(prof):
  for j in range(N+1):
   a=2*pi*j/N;vs.append((x+rr*sin(a),y+yy,z+rr*cos(a)));uv.append((j/N,i/(len(prof)-1)))
 for i in range(len(prof)-1):
  for j in range(N):
   a=i*(N+1)+j;fs.append((a,a+1,a+N+2,a+N+1))
 mesh(name+' tire',vs,fs,black,part,uv)
 cyl(name+' hub',(x,y-width*.51,z),(x,y+width*.51,z),r*.64,metal,part,n=32)
 for s in [-1,1]:
  cyl(name+' rim',(x,y+s*width*.53,z),(x,y+s*width*.57,z),r*.43,white,part,n=32)
  cyl(name+' axle',(x,y+s*width*.58,z),(x,y+s*width*.61,z),r*.14,dark,part,n=20)
  for j in range(8):
   a=2*pi*j/8;xx=x+r*.31*sin(a);zz=z+r*.31*cos(a)
   cyl(name+' hub bolt',(xx,y+s*width*.575,zz),(xx,y+s*width*.594,zz),.012 if r>.3 else .008,dark,part,n=8)
 # Circumferential tread grooves, modeled as fine black ribs.
 for yy in [-.27,0,.27]:
  pts=[(x+(r-.006)*sin(2*pi*j/64),y+width*yy,z+(r-.006)*cos(2*pi*j/64)) for j in range(65)]
  tube(name+' tread',pts,.004,dark,part)
bone_tails={}
brace_specs={}
# Heavy carrier landing gear: twin nose wheels and widely spaced single main wheels.
for side,s in [('L',-1),('R',1)]:
 wheel('Nose tire '+side,(-4.50,s*.185,.28),.28,.15,'Wheel_Nose_'+side)
 cyl('Nose fork '+side,(-4.43,s*.08,.55),(-4.50,s*.16,.28),.037,white,'Gear_Nose',n=16)
 bp='Brace_Nose_'+side;aa=(-3.60,s*.09,1.68);bb=(-4.39,s*.09,.84)
 bones[bp]=(aa,'Root');bone_tails[bp]=bb;brace_specs[bp]=(aa,bb,'Gear_Nose')
 cyl('Nose drag brace',aa,bb,.026,metal,bp,n=12)
 slab('Nose bay door '+side,[(-5.53,s*.34,1.67),(-3.97,s*.34,1.67),(-3.97,s*.34,1.43),(-4.18,s*.34,1.31),(-5.36,s*.34,1.31),(-5.53,s*.34,1.44)],.030,radome,'Door_Nose_'+side,axis='Y')
cyl('Nose shock strut',(-4.25,0,1.67),(-4.36,0,.87),.075,white,'Gear_Nose',n=24)
cyl('Nose chrome oleo',(-4.34,0,.94),(-4.43,0,.51),.046,chrome,'Gear_Nose',n=20)
cyl('Nose axle',(-4.5,-.28,.28),(-4.5,.28,.28),.052,metal,'Gear_Nose',n=20)
tube('Nose hose',[(-4.25,.10,1.60),(-4.29,.12,1.0),(-4.45,.14,.56)],.010,black,'Gear_Nose')
box('Nose gear well',(-4.70,0,1.67),(1.65,.66,.025),black,bev=.04)
for z in [1.10,1.24]:sphere('Nose landing light',(-4.38,-.10,z),(.055,.035,.055),white,'Gear_Nose',segments=16,rings=8)
bones['Launch_Bar']=((-4.40,0,.64),'Gear_Nose')
for s in [-1,1]:cyl('Catapult launch bar',(-4.40,s*.09,.64),(-5.09,s*.06,.84),.025,metal,'Launch_Bar',n=12)
box('Launch shuttle fitting',(-5.12,0,.84),(.11,.18,.075),dark,'Launch_Bar',bev=.015)
for side,s in [('L',-1),('R',1)]:
 part='Gear_Main_'+side;wp='Wheel_Main_'+side
 wheel('Main tire '+side,(2.42,s*1.86,.40),.40,.29,wp)
 cyl('Main trunnion',(1.85,s*1.03,1.43),(2.13,s*1.42,1.00),.085,white,part,n=24)
 cyl('Main shock housing',(2.13,s*1.42,1.0),(2.29,s*1.66,.69),.075,white,part,n=24)
 cyl('Main oleo',(2.25,s*1.59,.77),(2.40,s*1.79,.43),.046,chrome,part,n=20)
 cyl('Main axle',(2.42,s*1.57,.40),(2.42,s*1.89,.40),.064,metal,part,n=20)
 bp='Brace_Main_'+side;aa=(1.12,s*1.06,1.43);bb=(2.13,s*1.42,1.0)
 bones[bp]=(aa,'Root');bone_tails[bp]=bb;brace_specs[bp]=(aa,bb,part)
 cyl('Drag brace',aa,bb,.036,metal,bp,n=14)
 cyl('Side stay',(2.52,s*.85,1.35),(2.22,s*1.55,.84),.033,white,part,n=14)
 tube('Main brake hose',[(1.88,s*1.11,1.40),(2.14,s*1.51,1.05),(2.35,s*1.77,.63),(2.42,s*1.68,.44)],.011,black,part)
 cyl('Torque link A',(2.20,s*1.52,.93),(2.43,s*1.58,.83),.021,dark,part,n=10)
 cyl('Torque link B',(2.43,s*1.58,.83),(2.39,s*1.75,.56),.021,dark,part,n=10)
 box('Main gear well',(2.3,s*1.08,1.43),(1.80,.61,.024),black,bev=.04)
 slab('Main bay door '+side,[(1.17,s*1.30,1.46),(2.98,s*1.30,1.46),(3.00,s*1.30,.94),(2.70,s*1.30,.84),(1.19,s*1.30,.99)],.038,storemat,'Door_Main_'+side,axis='Y')
 slab('Main leg cover '+side,[(2.09,s*1.53,1.03),(2.35,s*1.77,.60),(2.67,s*1.77,.62),(2.40,s*1.53,1.07)],.035,storemat,part,axis='Y')

def radial_fin(name,cx,y,z,coords,angle,mat,part,t=.008):
 rad=Vector((0,cos(angle),sin(angle)));tang=Vector((0,-sin(angle),cos(angle)))
 pts=[Vector((cx+x,y,z))+r*rad for x,r in coords];vs=[tuple(p+s*t*.5*tang) for s in [-1,1] for p in pts];n=len(pts)
 fs=[tuple(range(n-1,-1,-1)),tuple(range(n,n*2))]+[(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)]
 return mesh(name,vs,fs,mat,part,smooth=False)
def store_body(name,cx,y,z,length,r,prof,mat,part):
 rows=[]
 for i in range(50):
  t=-.5+i/49;rr=max(.003,interp(prof,t)*r);rows.append((cx+t*length,rr,rr,z,y))
 return loft(name,rows,mat,part,n=28)
def band(name,x,y,z,r,mat,part,width=.028):
 return loft(name,[(x-width/2,r,r,z,y),(x+width/2,r,r,z,y)],mat,part,n=28,cap=False)

# Full external visual loadout across the eleven stations. These are separate rigid meshes.
def radar_missile(cx,y,z,part):
 r=.089
 store_body('AIM-120 style missile',cx,y,z,3.66,r,[(-.5,.015),(-.46,.46),(-.36,.95),(-.33,1),(.47,1),(.5,.86)],storemat,part)
 store_body('Ceramic radome',cx-1.515,y,z,.63,r,[(-.5,.018),(-.22,.51),(.5,.98)],white,part)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('AMRAAM main fin',cx,y,z,[(-.4,r),(.14,.265),(.57,.265),(.56,r)],a,storemat,part)
  radial_fin('AMRAAM tail fin',cx,y,z,[(1.08,r),(1.38,.23),(1.78,.23),(1.77,r)],a,storemat,part)
 for x,mat in [(cx-.82,yellow),(cx+.74,brown)]:band('Missile band',x,y,z,r*1.012,mat,part,.035)
def infrared_missile(cx,y,z,part):
 r=.063
 store_body('AIM-9X style missile',cx,y,z,3.02,r,[(-.5,.25),(-.46,.83),(-.42,1),(.49,1),(.5,.87)],storemat,part)
 sphere('IR seeker',(cx-1.51,y,z),(.050,.054,.054),glass,part,segments=16,rings=8)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('IR forward fin',cx,y,z,[(-1.11,r),(-1.08,.13),(-.87,.13),(-.82,r)],a,dark,part)
  radial_fin('IR aft fin',cx,y,z,[(1.08,r),(1.27,.18),(1.48,.18),(1.48,r)],a,storemat,part)
 for x,mat in [(cx-.60,yellow),(cx+.57,brown)]:band('IR missile band',x,y,z,r*1.012,mat,part)
def tank(cx,y,z,part):
 store_body('480-gallon style tank',cx,y,z,4.90,.385,[(-.5,.012),(-.44,.39),(-.32,.80),(-.16,1),(.17,1),(.34,.72),(.46,.25),(.5,.015)],storemat,part)
 for a in [0,pi]:radial_fin('Tank fin',cx,y,z,[(1.85,.16),(2.13,.44),(2.33,.44),(2.42,.03)],a,storemat,part,t=.015)
def bomb(cx,y,z,part):
 r=.23
 store_body('JDAM-style 2000lb bomb',cx,y,z,3.85,r,[(-.5,.025),(-.43,.55),(-.31,.94),(-.17,1),(.19,1),(.33,.72),(.43,.48),(.5,.48)],olive,part)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:radial_fin('Bomb tail vane',cx,y,z,[(1.1,.14),(1.40,.38),(1.91,.38),(1.91,.12)],a,storemat,part,t=.016)
 for a in [0,pi]:radial_fin('Bomb strake',cx,y,z,[(-.55,r),(-.38,r+.042),(.80,r+.042),(1.18,r*.75)],a,storemat,part,t=.026)
 band('Bomb yellow ring',cx-1.05,y,z,r*.972,yellow,part,.065)
# Three outward-toed pylons on each wing.
for side,s in [('L',-1),('R',1)]:
 infrared_missile(3.33,s*6.81,2.145,'Store_Tip_'+side)
 for label,y,x,z in [('Tank',2.52,.95,1.18),('Bomb',3.72,1.42,1.32),('Outer',5.26,2.42,1.65)]:
  start=len(meshes);part='Store_'+label+'_'+side
  bottom=z+(.385 if label=='Tank' else .23 if label=='Bomb' else .11)
  slab('Pylon '+label+' '+side,[(x-.80,s*y,2.18),(x+.84,s*y,2.18),(x+.58,s*y,bottom+.02),(x-.55,s*y,bottom+.02)],.115,storemat,axis='Y')
  box('Pylon adapter',(x,s*y,bottom+.02),(.90,.16,.065),dark,bev=.016)
  if label=='Tank':tank(x,s*y,z,part)
  elif label=='Bomb':bomb(x,s*y,z,part)
  else:radar_missile(x,s*y,z,part)
  # Visual toe-out preserves the characteristic Super Hornet pylon alignment.
  from mathutils import Matrix
  rot=Matrix.Rotation(math.radians(-s*3),4,'Z');pivot=Vector((x,s*y,z))
  for ob in meshes[start:]:
   world=ob.matrix_world.copy()
   for v in ob.data.vertices:
    p=world@v.co;v.co=world.inverted()@(pivot+rot.to_3x3()@(p-pivot))
tank(.75,0,.95,'Store_Center')
box('Centerline tank pylon',(.75,0,1.39),(1.05,.18,.22),storemat,bev=.025)
radar_missile(.25,1.49,1.12,'Store_Cheek_R')
box('Cheek launcher',(.20,1.35,1.24),(1.65,.14,.13),storemat,bev=.025)
store_body('ATFLIR targeting pod',-.10,-1.50,1.05,2.25,.18,[(-.5,.4),(-.38,1),(.35,1),(.48,.7),(.5,.45)],storemat,'ATFLIR_Pod')
sphere('ATFLIR gimbal',(-1.22,-1.50,1.05),(.20,.18,.18),dark,'ATFLIR_Pod',segments=24,rings=12)
cyl('ATFLIR optical window',(-1.404,-1.50,1.05),(-1.420,-1.50,1.05),.10,glass,'ATFLIR_Pod',n=24)
box('ATFLIR adapter',(-.10,-1.34,1.29),(.90,.20,.22),storemat,bev=.025)
print('SUPER HORNET GEOMETRY',len(meshes),flush=True)
exec(compile((BASE/'source'/'finish_asset.py').read_text(),str(BASE/'source'/'finish_asset.py'),'exec'))
