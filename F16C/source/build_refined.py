"""Reference-refined procedural F-16C visual game model, version 2. Run with Blender 4.0+.
blender --background --python source/build_refined.py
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
asset=bpy.data.collections.new('F16C_GAME_ASSET');scene.collection.children.link(asset)
rigparts={}; meshes=[]
DRAFT='--draft' in sys.argv

def material(name,color,metal=0,rough=.5,tex=None,alpha=1,emission=0):
 m=bpy.data.materials.new(name);m.use_nodes=True;m.diffuse_color=(*color,alpha)
 p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(*color,alpha)
 p.inputs['Metallic'].default_value=metal;p.inputs['Roughness'].default_value=rough;p.inputs['Alpha'].default_value=alpha
 if alpha<1:
  m.blend_method='BLEND';m.use_screen_refraction=True;m.show_transparent_back=False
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
wingmat=material('Flying surfaces • PBR',(.34,.39,.45),.18,.64,'Wings')
tailmat=material('Tail • USAF markings',(.36,.42,.48),.18,.64,'Tail')
storemat=material('Fuel tanks and stores • PBR',(.53,.58,.62),.12,.6,'Stores')
radome=material('Radome composite',(.13,.15,.17),.08,.54)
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
glass=material('Canopy tinted glass',(.19,.22,.16),.18,.14,alpha=.40)
screen=material('Cockpit displays',(.01,.11,.065),.15,.2,emission=.45)
seatmat=material('Seat upholstery',(.13,.15,.1),0,.95)

# Named rigid rig, -X forward, +Z up. Units: metres.
bones={'Root':((0,0,1.7),None),'Canopy':((-1.3,0,2.48),'Root'),
       'Rudder':((6.55,0,3.5),'Root'),'Gear_Nose':((-1.6,0,1.03),'Root'),
       'Wheel_Nose':((-1.9,0,.235),'Gear_Nose'),'Door_Nose':((-1.65,.28,1.03),'Root')}
for side,s in [('L',-1),('R',1)]:
 bones['Stabilator_'+side]=((5.35,s*.82,1.76),'Root')
 bones['Flaperon_'+side]=((3.04,s*2.8,1.82),'Root')
 bones['Leading_Flap_'+side]=((1.05,s*2.8,1.83),'Root')
 bones['Gear_Main_'+side]=((.90,s*.48,1.12),'Root')
 bones['Wheel_Main_'+side]=((1.72,s*1.15,.34),'Gear_Main_'+side)
 bones['Door_Main_'+side]=((.88,s*.82,1.35),'Root')
 bones['Airbrake_Upper_'+side]=((5.85,s*.98,1.81),'Root')
 bones['Airbrake_Lower_'+side]=((5.85,s*.98,1.79),'Root')
 for k,y in [('Tip',4.97),('Outer',3.72),('Bomb',2.62),('Tank',1.70)]:
  bones['Store_'+k+'_'+side]=((1.2,s*y,1.2),'Root')
bones['Store_Center']=((.8,0,.85),'Root')
bones['Targeting_Pod']=((-1.9,.73,1.00),'Root')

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
  ob.data.use_auto_smooth=True;n=ob.modifiers.new('Weighted normals','WEIGHTED_NORMAL');bpy.ops.object.modifier_apply(modifier=n.name)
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
   if skip_cockpit:
    xm=(sections[i][0]+sections[i+1][0])*.5
    outline=[(-4.95,0),(-4.65,.29),(-4.25,.48),(-3.65,.55),(-3.02,.53),(-2.43,.48),(-1.95,.32),(-1.60,0)]
    opening=0.0
    for (xa,wa),(xb,wb) in zip(outline[:-1],outline[1:]):
     if xa<=xm<=xb:opening=wa+(wb-wa)*(xm-xa)/(xb-xa);break
    angle=(j+.5)*2*pi/n
    ry=(sections[i][1]+sections[i+1][1])*.5
    if cos(angle)>0 and abs(ry*sin(angle))<opening*.92:continue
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

# Blended forebody / shoulders / engine casing.
profile=[(-6.70,.006,.006,1.62,.006,.006),(-6.4,.15,.15,1.65,.13,.12),(-5.8,.32,.32,1.70,.28,.23),(-5.0,.49,.49,1.78,.40,.34),(-4.65,.53,.53,1.80,.43,.37),(-4.3,.55,.57,1.82,.45,.37),(-3.8,.58,.65,1.85,.49,.36),(-3,.61,.81,1.86,.55,.35),(-2,.66,1.05,1.87,.63,.36),(-1,.72,1.22,1.85,.78,.65),(0,.75,1.38,1.80,.72,.82),(1.5,.78,1.43,1.80,.63,.85),(3.5,.72,1.38,1.82,.58,.80),(4.8,.66,1.20,1.82,.57,.69),(5.8,.61,1.08,1.81,.56,.62),(6.15,.60,.85,1.80,.57,.57),(6.36,.58,.60,1.80,.56,.56)]
canw=[(-4.3,0),(-4.15,.22),(-3.85,.38),(-3.25,.49),(-2.75,.50),(-2,.46),(-1.45,.39),(-1.1,.23),(-.85,0)]
canz=[(-4.3,2.29),(-4.15,2.42),(-3.8,2.73),(-3.2,3.04),(-2.7,3.08),(-2,3.0),(-1.4,2.84),(-.85,2.62)]
def surf(x,a):
 r,outer,z,top,bot=[interp(profile,x,c) for c in range(1,6)]
 si,co=sin(a),cos(a)
 y=r*si+(outer-r)*si*math.exp(-(co/.28)**2)
 zz=z+(top if co>=0 else bot)*co
 return (x,y,zz)
def opening(x):
 if not -4.3<x<-.85:return 0
 width=interp(canw,x);lo=0.;hi=pi/2
 for _ in range(32):
  mid=(lo+hi)/2
  if surf(x,mid)[1]<width:lo=mid
  else:hi=mid
 return (lo+hi)/2
vs=[];fs=[];uv=[];nr=136;na=80
xs=sorted(set([-6.7+i*13.06/nr for i in range(nr+1)]+[-4.65,-4.3,-.85]))
for x in xs:
 cut=opening(x)
 for j in range(na+1):
  a=cut+(2*pi-2*cut)*j/na;vs.append(surf(x,a));uv.append(((x+6.7)/13.06,a/(2*pi)))
for i in range(len(xs)-1):
 for j in range(na):
  a=i*(na+1)+j;fs.append((a,a+1,a+na+2,a+na+1))
body=mesh('Continuous blended fuselage',vs,fs,paint,uv=uv)
body.data.materials.append(radome)
for p in body.data.polygons:
 if sum(body.data.vertices[v].co.x for v in p.vertices)/len(p.vertices)<-4.65:p.material_index=1
cyl('Nose pitot',(-7.53,0,1.62),(-6.64,0,1.62),.008,metal,r2=.032,n=16)
# Thin radome joint; not an oversized contrasting ring.
tube('Radome joint',[surf(-4.65,j*2*pi/96) for j in range(97)],.006,dark)
for s in [-1,1]:
 p1=surf(-4.9,s*pi*.30);p2=surf(-4.55,s*pi*.30)
 cyl('AOA vane base',p1,(p1[0],p1[1]+s*.035,p1[2]),.025,metal,n=12)
 slab('AOA vane',[(p1[0]-.07,p1[1]+s*.04,p1[2]),(p1[0]+.10,p1[1]+s*.04,p1[2]),(p1[0]+.05,p1[1]+s*.15,p1[2])],.005,metal)

# Thin four-percent airfoil, joined at the wide shoulder.
def wing_y(y):
 t=(y-1.32)/(4.82-1.32);return -.22+2.82*t,3.70+.04*t

def wing_patch(name,s,y0,y1,c0,c1,part,ny=16,nc=10,constant_hinge=False):
 vs=[];uv=[];fs=[]
 for side in [1,-1]:
  for i in range(ny+1):
   y=y0+(y1-y0)*i/ny;le,te=wing_y(y);ch=te-le
   for j in range(nc+1):
    lo=(3.04-le)/ch if c0=='hinge' else c0
    hi=(3.04-le)/ch if c1=='hinge' else c1
    f=lo+(hi-lo)*j/nc;x=le+ch*f
    ht=5*.04*ch*(.2969*sqrt(max(f,0))-.126*f-.3516*f*f+.2843*f**3-.1036*f**4)
    z=1.82+side*max(.0015,ht)-.014*(y-1.32)
    vs.append((x,s*y,z));uv.append((((x+.6)/5)*.5+(.5 if s>0 else 0),y/5*.5+(.5 if side>0 else 0)))
 n=(ny+1)*(nc+1)
 for k in range(2):
  for i in range(ny):
   for j in range(nc):
    a=k*n+i*(nc+1)+j;fs.append((a,a+1,a+nc+2,a+nc+1))
 for i in range(ny):
  for j in [0,nc]:
   a=i*(nc+1)+j;b=(i+1)*(nc+1)+j;fs.append((a,b,b+n,a+n))
 for j in range(nc):
  for i in [0,ny]:
   a=i*(nc+1)+j;fs.append((a,a+1,a+1+n,a+n))
 return mesh(name,vs,fs,wingmat,part,uv)
for side,s in [('L',-1),('R',1)]:
 wing_patch('Wing core '+side,s,1.32,4.82,.16,'hinge','Root')
 wing_patch('Leading edge flap '+side,s,1.32,4.82,0,.159,'Leading_Flap_'+side)
 wing_patch('Trailing root '+side,s,1.32,1.67,'hinge',1,'Root',ny=2,nc=4)
 wing_patch('Flaperon '+side,s,1.68,4.43,'hinge',1,'Flaperon_'+side,ny=12,nc=5)
 wing_patch('Trailing tip '+side,s,4.44,4.82,'hinge',1,'Root',ny=2,nc=4)
 # Wingtip launch rail.
 box('Wingtip rail '+side,(2.98,s*4.88,1.78),(2.05,.17,.12),storemat,bev=.035)
 cyl('Wingtip nav '+side,(2.50,s*4.969,1.79),(2.67,s*4.969,1.79),.026,red if s<0 else green,n=16)
 # Stabilator: thin, swept, and clipped at the outer corner.
 outline=[(4.45,s*.83,1.76),(5.96,s*3.0,1.73),(6.98,s*3.0,1.73),(7.18,s*2.78,1.73),(7.08,s*.80,1.76)]
 def tailuv(p,sgn):return (((p[0]-4.3)/3.3)*.5+(.5 if s>0 else 0),abs(p[1])/5*.5+(.5 if sgn>0 else 0))
 slab('All-moving stabilator '+side,outline,.045,wingmat,'Stabilator_'+side,uvfn=tailuv)
 for y in [2.15,2.55,2.87]:cyl('Static wick tail',(7.10,s*y,1.74),(7.29,s*y,1.74),.006,dark,'Stabilator_'+side,n=6)
 for y in [3.5,4.1,4.55]:cyl('Static wick wing',(3.74,s*y,1.79),(3.94,s*y,1.79),.005,dark,n=6)
 # Split speed-brake leaves form the aft shoulder fairings.
 for pos,z in [('Upper',1.83),('Lower',1.77)]:
  slab('Split speedbrake '+pos+' '+side,[(5.83,s*.76,z),(5.83,s*1.10,z),(6.90,s*.96,z),(6.97,s*.67,z)],.035,wingmat,'Airbrake_'+pos+'_'+side,uvfn=tailuv)
 # Canted ventral fins.
 slab('Ventral strake '+side,[(4.15,s*.52,1.22),(5.90,s*.55,1.22),(5.68,s*.85,.73),(4.65,s*.79,.64)],.045,storemat,axis='Y')

# Swept vertical tail and dorsal root fairing.
def fin_uv(p,s):return ((p[0]-3)/4.6,(p[2]-2.35)/2.53)
slab('Dorsal tail fillet',[(2.05,0,2.39),(4.10,0,2.96),(6.32,0,2.45),(6.20,0,2.34)],.16,tailmat,axis='Y',uvfn=fin_uv)
slab('Vertical fin',[(3.87,0,2.55),(4.12,0,2.98),(6.20,0,4.80),(6.89,0,4.80),(5.77,0,2.46)],.10,tailmat,axis='Y',uvfn=fin_uv)
slab('Rudder',[(5.79,0,2.47),(6.91,0,4.79),(7.27,0,4.79),(6.29,0,2.47)],.065,tailmat,'Rudder',axis='Y',uvfn=fin_uv)
loft('Tail tip RWR',[(6.12,.018,.035,4.83,0),(6.20,.06,.05,4.83,0),(7.42,.055,.05,4.83,0),(7.53,.008,.025,4.83,0)],storemat,n=16)
loft('Fin root fairing',[(2.0,.015,.02,2.38,0),(3.2,.17,.16,2.41,0),(4.4,.18,.19,2.40,0),(5.8,.15,.14,2.40,0),(6.40,.03,.04,2.40,0)],storemat,n=24)
for x,z in [(4.85,3.63),(5.69,4.38)]:cyl('Fin receiver',(x,-.085,z),(x+.23,-.085,z),.023,storemat,n=10)
cyl('Tail arresting hook',(4.60,0,1.10),(6.52,0,1.08),.029,metal,n=12)
tube('Hook end',[(6.42,0,1.08),(6.60,0,1.01),(6.68,0,1.06)],.035,dark)

# Distinct flattened upper lip and deep curved chin intake.
def intake_shape(x,ry,top,bot,zc,a):
 c=cos(a);return(x,ry*sin(a),zc+(top*c**.36 if c>=0 else -bot*(-c)**.84))
intsec=[(-2.79,.615,.245,.42,1.285),(-2.62,.63,.25,.43,1.285),(-2.20,.645,.26,.43,1.285),(-1.5,.67,.30,.44,1.30),(-.7,.72,.40,.44,1.34),(.3,.75,.46,.43,1.38)]
vs=[];fs=[];uv=[];N=64
for x,ry,top,bot,zc in intsec:
 for j in range(N+1):
  vs.append(intake_shape(x,ry,top,bot,zc,2*pi*j/N));uv.append(((x+2.79)/3.09,j/N))
for i in range(len(intsec)-1):
 for j in range(N):
  a=i*(N+1)+j;fs.append((a,a+1,a+N+2,a+N+1))
mesh('Inlet outer casing',vs,fs,storemat,uv=uv)
vs=[];fs=[]
for x,ry,t,b,z in [(-2.79,.615,.245,.42,1.285),(-2.81,.567,.203,.37,1.285),(-2.63,.555,.20,.37,1.29),(-.7,.52,.28,.34,1.36)]:
 for j in range(N+1):vs.append(intake_shape(x,ry,t,b,z,2*pi*j/N))
for i in range(3):
 for j in range(N):
  a=i*(N+1)+j;fs.append((a,a+1,a+N+2,a+N+1))
inlet=mesh('Rounded inlet rim and inner duct',vs,fs,storemat)
inlet.data.materials.append(dark)
for p in inlet.data.polygons:
 if p.index>=N:p.material_index=1
mesh('Inlet depth shadow',[intake_shape(-.69,.52,.28,.34,1.36,2*pi*j/N) for j in range(N)],[tuple(range(N))],black)
slab('Intake splitter',[(-2.91,-.53,1.62),(-2.91,.53,1.62),(-1.8,.68,1.66),(-1.8,-.68,1.66)],.045,storemat)
for s in [-1,1]:cyl('Splitter mount',(-2.05,s*.30,1.52),(-2.05,s*.30,1.73),.035,dark,n=12)

# Open single-engine exhaust with individual metal turkey feathers.
loft('Exhaust shroud',[(6.23,.595,.575,1.80,0),(6.42,.58,.56,1.80,0)],metal,n=64,cap=False)
for j in range(20):
 a0=j*2*pi/20+.009;a1=(j+1)*2*pi/20-.009;vs=[]
 for x,r in [(6.39,.576),(6.61,.545),(6.98,.462)]:
  for a in [a0,(a0+a1)/2,a1]:vs.append((x,r*sin(a),1.80+r*cos(a)))
 mesh('Nozzle petal',vs,[(0,1,4,3),(1,2,5,4),(3,4,7,6),(4,5,8,7)],nozzle, smooth=False)
 tube('Nozzle petal seam',[(6.42,.579*sin(a0),1.80+.579*cos(a0)),(6.97,.464*sin(a0),1.80+.464*cos(a0))],.006,metal)
loft('Exhaust inner tunnel',[(5.92,.39,.39,1.80,0),(6.97,.443,.443,1.80,0)],dark,n=48,cap=False)
loft('Exhaust deep shadow',[(5.90,.39,.39,1.80,0),(5.91,.39,.39,1.80,0)],black,n=48)
for j in range(12):
 a=j*pi/6;cyl('Turbine silhouette',(5.94,.10*sin(a),1.8+.10*cos(a)),(5.94,.33*sin(a+.18),1.8+.33*cos(a+.18)),.012,nozzle,n=6)

# Continuous bubble with only the characteristic slanted aft bow.
def canopy_pt(x,q):
 w=interp(canw,x);base=surf(x,opening(x))[2];crown=interp(canz,x)
 return (x,w*cos(q),base+(crown-base)*sin(q))
def seam(q):return -1.30-.50*sin(q)
for fixed,part in [(False,'Canopy'),(True,'Root')]:
 vs=[];fs=[];uv=[];NQ=40;NX=34 if not fixed else 14
 for i in range(NX+1):
  t=i/NX
  for j in range(NQ+1):
   q=pi*j/NQ;xa=seam(q) if fixed else -4.30;xb=-.85 if fixed else seam(q);x=xa+(xb-xa)*t
   vs.append(canopy_pt(x,q));uv.append((t,j/NQ))
 for i in range(NX):
  for j in range(NQ):
   a=i*(NQ+1)+j;fs.append((a,a+1,a+NQ+2,a+NQ+1))
 mesh('Fixed rear glazing' if fixed else 'Frameless canopy bubble',vs,fs,glass,part,uv)
for q in [0,pi]:
 tube('Canopy lower sill',[canopy_pt(-4.30+3*i/60,q) for i in range(61)],.020,radome,'Canopy')
 tube('Fixed rear sill',[canopy_pt(-1.30+.45*i/16,q) for i in range(17)],.018,radome)
tube('Aft canopy bow',[canopy_pt(seam(pi*j/48),pi*j/48) for j in range(49)],.024,storemat,'Canopy')
# A recessed cockpit interior, ACES-style seat and right-hand stick.
box('Cockpit tub',(-2.65,0,2.12),(2.90,.83,.13),black,bev=.05)
box('Seat pan',(-2.38,0,2.30),(.55,.44,.12),seatmat,bev=.04)
back=box('Reclined seat',(-2.11,0,2.63),(.13,.48,.64),dark,bev=.03);back.rotation_euler.y=pi/6
box('Seat cushion',(-2.19,0,2.61),(.13,.39,.43),seatmat,bev=.03).rotation_euler.y=pi/6
box('Headbox',(-1.96,0,2.86),(.23,.33,.20),black,bev=.035)
for s in [-1,1]:
 box('Side console',(-2.97,s*.33,2.33),(1.13,.14,.16),dark,bev=.02)
 cyl('Seat rail',(-2.37,s*.24,2.30),(-2.0,s*.24,2.92),.018,metal,n=10)
 tube('Harness',[(-2.10,s*.12,2.85),(-2.23,s*.16,2.60),(-2.46,s*.15,2.39)],.014,seatmat)
 for i in range(7):box('Switch',(-3.4+i*.12,s*.33,2.42),(.017,.02,.015),white,bev=0)
box('Instrument coaming',(-3.63,0,2.50),(.37,.66,.16),black,bev=.07)
box('Instrument face',(-3.45,0,2.44),(.03,.65,.30),dark,bev=.02)
for yy in [-.19,.19]:
 box('MFD',(-3.428,yy,2.48),(.013,.18,.15),black,bev=.006)
 box('MFD screen',(-3.417,yy,2.48),(.006,.145,.115),screen,bev=0)
box('HUD pedestal',(-3.73,0,2.62),(.21,.20,.08),dark,bev=.01)
hud=box('HUD combiner',(-3.70,0,2.74),(.012,.20,.17),glass,bev=.005);hud.rotation_euler.y=-.18
cyl('Side stick',(-2.93,.30,2.41),(-2.94,.30,2.57),.018,black,n=12)
box('Throttle',(-3.05,-.31,2.45),(.15,.06,.07),black,bev=.015)
# Flush left cannon opening and subtle cooling slots.
p=surf(-2.40,-1.10)
sphere('Cannon recess',(p[0],p[1]-.012,p[2]),(.28,.016,.065),dark,segments=24,rings=8)
for i in range(4):
 x=-2.23+i*.10;p=surf(x,-1.08);cyl('Cannon vent',(x,p[1]-.018,p[2]-.045),(x,p[1]-.018,p[2]+.045),.008,black,n=8)
# Small dorsal blades and IFF antenna strips.
slab('Dorsal antenna',[(1.0,0,2.44),(1.28,0,2.44),(1.22,0,2.68),(1.12,0,2.67)],.023,storemat,axis='Y')
for yy in [-.16,-.055,.055,.16]:
 p=surf(-4.33,.0);slab('IFF blade',[(-4.52,yy,2.22),(-4.25,yy,2.29),(-4.30,yy,2.36)],.015,storemat,axis='Y')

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
wheel('Nose wheel',(-1.90,0,.235),.235,.15,'Wheel_Nose')
cyl('Nose shock cylinder',(-1.60,0,1.03),(-1.72,0,.60),.052,white,'Gear_Nose',n=20)
cyl('Nose piston',(-1.71,0,.66),(-1.84,0,.37),.030,chrome,'Gear_Nose',n=20)
for s in [-1,1]:
 cyl('Nose fork',(-1.83,s*.045,.41),(-1.90,s*.09,.235),.024,white,'Gear_Nose',n=14)
 cyl('Nose drag brace',(-1.1,s*.07,1.02),(-1.72,s*.07,.65),.022,metal,'Gear_Nose',n=12)
tube('Nose hydraulic hose',[(-1.60,.06,1.0),(-1.67,.09,.71),(-1.85,.10,.39)],.008,black,'Gear_Nose')
box('Nose bay',(-1.35,0,1.075),(1.18,.47,.02),black,bev=.03)
slab('Single nose gear door',[(-2.20,.28,1.03),(-1.00,.28,1.03),(-1.00,.28,.71),(-1.14,.28,.62),(-2.20,.28,.62)],.035,storemat,'Door_Nose',axis='Y')
for x in [-1.95,-1.77]:cyl('Door landing light',(x,.298,.82),(x,.32,.82),.055,white,'Door_Nose',n=20)
for side,s in [('L',-1),('R',1)]:
 part='Gear_Main_'+side;wp='Wheel_Main_'+side
 wheel('Main wheel '+side,(1.72,s*1.15,.34),.34,.235,wp)
 cyl('Main upper shock',(.90,s*.48,1.12),(1.37,s*.89,.62),.065,white,part,n=20)
 cyl('Main oleo',(1.31,s*.84,.69),(1.64,s*1.12,.38),.038,chrome,part,n=20)
 cyl('Axle',(1.72,s*.97,.34),(1.72,s*1.18,.34),.055,metal,part,n=20)
 cyl('Main forward brace',(.25,s*.47,1.08),(1.21,s*.76,.78),.027,metal,part,n=12)
 cyl('Main sidestay',(.90,s*.33,1.10),(1.34,s*.92,.66),.028,white,part,n=12)
 tube('Brake hose',[(.92,s*.54,1.11),(1.20,s*.89,.85),(1.50,s*1.10,.55),(1.72,s*1.02,.37)],.009,black,part)
 cyl('Torque link A',(1.22,s*.84,.81),(1.51,s*.90,.76),.018,dark,part,n=10)
 cyl('Torque link B',(1.51,s*.90,.76),(1.55,s*1.03,.49),.018,dark,part,n=10)
 box('Main bay '+side,(1.45,s*.64,1.00),(1.8,.46,.025),black,bev=.06)
 slab('Main gear door '+side,[(.10,s*.82,1.35),(1.51,s*.82,1.35),(1.51,s*.82,.88),(1.29,s*.82,.83),(.14,s*.82,.91)],.04,storemat,'Door_Main_'+side,axis='Y')
 # Small visible inner hinge actuators.
 cyl('Door actuator',(.48,s*.59,1.2),(.48,s*.81,1.06),.018,chrome,'Door_Main_'+side,n=10)

# Separate visual stores. Distinct missile profiles, fins and full-size bomb bodies.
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
for side,s in [('L',-1),('R',1)]:
 for label,yy,xx,base in [('Tank',1.70,.35,1.46),('Bomb',2.62,1.1,1.32),('Outer',3.72,2.0,1.36)]:
  y=s*yy
  slab('Pylon '+label+' '+side,[(xx-.65,y,1.80),(xx+.64,y,1.80),(xx+.48,y,base),(xx-.42,y,base)],.095,storemat,axis='Y')
  box('Pylon shoe '+label,(xx,y,base),(.70,.13,.065),dark,bev=.018)
 # AIM-120-like radar missile.
 cx,y,z=2.22,s*4.97,1.78;r=.089;part='Store_Tip_'+side
 prof=[(-.5,.02),(-.46,.48),(-.37,.94),(-.34,1),(.46,1),(.50,.88)]
 store_body('Radar missile '+side,cx,y,z,3.66,r,prof,storemat,part)
 store_body('Radar missile ceramic nose',cx-1.515,y,z,.63,r,[(-.5,.02),(-.24,.50),(.5,.97)],white,part)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('Radar main fin',cx,y,z,[(-.40,r),(.15,.265),(.57,.265),(.56,r)],a,storemat,part)
  radial_fin('Radar tail fin',cx,y,z,[(1.08,r),(1.38,.23),(1.78,.23),(1.77,r)],a,storemat,part)
 for x,mat in [(cx-.82,yellow),(cx+.74,brown)]:band('Missile band',x,y,z,r*1.012,mat,part,.035)
 # AIM-9-like infrared missile: short fore canards and larger aft fins.
 cx,y,z=1.93,s*3.72,1.24;r=.063;part='Store_Outer_'+side
 store_body('Infrared missile '+side,cx,y,z,2.87,r,[(-.5,.25),(-.46,.83),(-.42,1),(.49,1),(.5,.85)],storemat,part)
 sphere('Infrared seeker',(cx-1.435,y,z),(.047,.052,.052),glass,part,segments=16,rings=8)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('IR canard',cx,y,z,[(-1.11,r),(-1.19,.175),(-.98,.175),(-.88,r)],a,dark,part)
  radial_fin('IR tail fin',cx,y,z,[(.70,r),(.96,.275),(1.40,.275),(1.40,r)],a,storemat,part)
  p=Vector((cx+1.33,y,z))+Vector((0,cos(a),sin(a)))*.25
  sphere('Rolleron',p,(.045,.025,.025),dark,part,segments=12,rings=6)
 for x,mat in [(cx-.63,yellow),(cx+.50,brown)]:band('IR band',x,y,z,r*1.012,mat,part)
 # Two 2,000 lb class visual bomb shapes, no functional internals.
 cx,y,z=1.05,s*2.62,1.04;r=.23;part='Store_Bomb_'+side
 store_body('2000lb class bomb '+side,cx,y,z,3.30,r,[(-.5,.03),(-.43,.50),(-.30,.91),(-.18,1),(.18,1),(.32,.73),(.43,.45),(.50,.45)],olive,part)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:radial_fin('Bomb tail vane',cx,y,z,[(.91,.14),(1.17,.39),(1.65,.39),(1.65,.11)],a,olive,part,t=.015)
 band('Bomb identification',cx-.85,y,z,r*.955,yellow,part,.07)
 for a in [0,pi]:radial_fin('Bomb cable cover',cx,y,z,[(-.60,r),(-.60,r+.022),(.82,r+.022),(.82,r)],a,olive,part,t=.023)
 # Long pointed external fuel tanks.
 cx,y,z=.30,s*1.70,1.08;r=.33;part='Store_Tank_'+side
 store_body('External tank '+side,cx,y,z,4.60,r,[(-.5,.01),(-.45,.33),(-.35,.72),(-.20,.97),(.0,1),(.25,.93),(.39,.58),(.5,.015)],storemat,part)
 for a in [0,pi]:radial_fin('Tank tail fin',cx,y,z,[(1.56,.18),(1.95,.43),(2.15,.43),(2.26,.04)],a,storemat,part,t=.014)
# Fuselage-mounted pods.
store_body('Centerline ECM',.8,0,.79,2.35,.14,[(-.5,.15),(-.45,.83),(-.34,1),(.34,1),(.45,.83),(.5,.15)],storemat,'Store_Center')
box('ECM mount',(.8,0,.98),(.75,.14,.16),dark,bev=.02)
store_body('Targeting pod',-1.77,.77,1.02,2.16,.165,[(-.5,.35),(-.40,1),(.35,1),(.5,.5)],storemat,'Targeting_Pod')
sphere('Targeting gimbal',(-2.83,.77,1.02),(.18,.16,.16),dark,'Targeting_Pod',segments=24,rings=12)
cyl('Targeting optical window',(-2.987,.77,1.02),(-3.004,.77,1.02),.085,glass,'Targeting_Pod',n=24)
box('Targeting attachment',(-1.8,.67,1.31),(.65,.19,.16),dark,bev=.02)
print('REBUILT GEOMETRY',len(meshes),flush=True)
exec(compile((BASE/'source'/'finish_asset.py').read_text(),str(BASE/'source'/'finish_asset.py'),'exec'))
