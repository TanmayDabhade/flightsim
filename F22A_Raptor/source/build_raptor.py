"""Procedural F-22A Raptor visual game asset. Run with Blender 4.3+.
blender --background --python source/build_raptor.py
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
asset=bpy.data.collections.new('F22A_GAME_ASSET');scene.collection.children.link(asset)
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

paint=material('Raptor gray camouflage • PBR',(.35,.40,.45),.32,.58,'Airframe')
wingmat=paint
tailmat=material('Low visibility USAF fin markings',(.35,.40,.45),.30,.60,'Tail')
storemat=material('Internal stores • PBR',(.58,.62,.65),.12,.62,'Stores')
radome=material('Radome composite',(.34,.39,.43),.10,.60)
edge=material('Pale gray edge treatment',(.43,.48,.52),.24,.57)
metal=material('Brushed alloy',(.40,.44,.47),.82,.29)
chrome=material('Hydraulic chrome',(.65,.69,.71),.93,.19)
nozzle=material('Heat treated nozzle alloy',(.17,.19,.21),.82,.43)
dark=material('Mechanical charcoal',(.045,.054,.063),.44,.48)
black=material('Rubber and anti-glare black',(.013,.018,.023),.01,.84)
white=material('Landing gear enamel',(.65,.68,.69),.18,.45)
baymat=material('Weapons bay interior',(.34,.39,.36),.12,.65)
yellow=material('Safety yellow',(.75,.55,.10),.05,.58)
brown=material('Motor identification band',(.24,.11,.045),.05,.62)
glass=material('Gold tinted canopy',(.41,.29,.11),.24,.11,alpha=.48)
glass.node_tree.nodes.get('Principled BSDF').inputs['Transmission Weight'].default_value=.43
screen=material('Cockpit display green',(.008,.14,.075),.08,.24,emission=.45)
seatmat=material('Seat upholstery',(.12,.15,.11),0,.90)
red=material('Port navigation light',(.50,.008,.004),.1,.18,emission=1.0)
green=material('Starboard navigation light',(.006,.40,.12),.1,.18,emission=1.0)
exec(compile((BASE/'source'/'mesh_helpers.py').read_text(),str(BASE/'source'/'mesh_helpers.py'),'exec'))

def atlas(p,top=True):return ((p[0]+9.45)/18.9,(p[1]+6.78)/13.56*.5+(.5 if top else 0))
def assign_atlas(ob):
 layer=ob.data.uv_layers.active or ob.data.uv_layers.new(name='UVMap')
 for f in ob.data.polygons:
  for li in f.loop_indices:layer.data[li].uv=atlas(ob.data.vertices[ob.data.loops[li].vertex_index].co,f.normal.z>=0)
def cut(ob,cutter):
 bpy.context.view_layer.objects.active=ob
 mod=ob.modifiers.new('Recessed opening','BOOLEAN');mod.operation='DIFFERENCE';mod.solver='EXACT';mod.object=cutter
 bpy.ops.object.modifier_apply(modifier=mod.name)
 if cutter in meshes:meshes.remove(cutter)
 bpy.data.objects.remove(cutter,do_unlink=True)
def prism(name,poly,z0,z1,mat=paint,part='Root'):
 n=len(poly);vs=[(x,y,z) for z in [z0,z1] for x,y in poly]
 return mesh(name,vs,[tuple(range(n-1,-1,-1)),tuple(range(n,2*n))]+[(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)],mat,part,smooth=False)
def textmesh(label,loc,size,rot,mat=dark,part='Root'):
 curve=bpy.data.curves.new(label,'FONT');curve.body=label;curve.size=size;curve.extrude=.0003;curve.align_x='CENTER'
 ob=bpy.data.objects.new(label,curve);asset.objects.link(ob);ob.location=loc;ob.rotation_euler=rot
 bpy.ops.object.select_all(action='DESELECT');ob.select_set(True);bpy.context.view_layer.objects.active=ob;bpy.ops.object.convert(target='MESH');reg(ob,mat,part,False);return ob

bones={'Root':((0,0,2),None),'Canopy':((-3.40,0,2.76),'Root'),
 'Gear_Nose':((-5.15,0,1.64),'Root'),'Wheel_Nose':((-5.38,0,.30),'Gear_Nose'),
 'Door_Nose_L':((-5.45,-.35,1.68),'Root'),'Door_Nose_R':((-5.45,.35,1.68),'Root'),
 'Tailhook':((6.45,0,1.64),'Root'),'Refuel_Door':((-2.65,0,2.76),'Root')}
bone_tails={};brace_specs={}
for side,s in [('L',-1),('R',1)]:
 for name,head in [('Flap',(4.57,s*3.1,2.18)),('Aileron',(4.33,s*5.5,2.17)),('Leading_Edge',(1.1,s*4.1,2.22)),('Stabilator',(7.1,s*1.65,2.10)),('Rudder',(6.80,s*2.00,3.50)),('Nozzle',(7.43,s*.90,2.07)),('Main_Bay_Door',(-.5,s*1.11,1.26)),('Side_Bay_Door',(-.5,s*1.92,2.02)),('Side_Rail',(-.45,s*1.48,1.64)),('Gear_Main',(2.35,s*1.18,1.62)),('Door_Main',(2.9,s*1.73,1.50))]:bones[name+'_'+side]=(head,'Root')
 bones['Wheel_Main_'+side]=((2.62,s*1.63,.43),'Gear_Main_'+side)
 bones['Store_Side_'+side]=((-.45,s*1.48,1.64),'Side_Rail_'+side)
 for i,y in enumerate([.185,.555,.925]):bones['Store_Main_'+side+str(i+1)]=((-.45,s*y,1.67),'Root')

# Blended fuselage: a narrow chined nose expands into the deep twin-engine body.
profile=[(-9.45,.006,2.06,.006,.006),(-9.1,.18,2.07,.08,.08),(-8.5,.37,2.09,.16,.13),(-7.6,.55,2.12,.26,.23),(-6.65,.68,2.15,.40,.35),(-5.7,.76,2.17,.52,.48),(-4.75,.86,2.17,.61,.58),(-3.8,1.78,2.15,.59,.78),(-2.5,1.95,2.14,.61,.87),(-.6,2.12,2.14,.56,.89),(1.5,2.18,2.14,.55,.89),(3.5,2.10,2.14,.56,.82),(5.5,1.98,2.14,.49,.65),(6.8,1.83,2.13,.40,.50),(7.45,1.72,2.10,.33,.39)]
def surf(x,a):
 w,z,top,bot=[interp(profile,x,c) for c in range(1,5)];sn,cs=sin(a),cos(a)
 y=w*sn
 zz=z+(top*cs**.75 if cs>=0 else -bot*sqrt(max(0,1-abs(sn)**4)))
 if cs>0 and x>1.0:
  zz+=.11*min(1,(x-1)/3)*math.exp(-((abs(y)-.97)/.50)**2)*cs
 return (x,y,zz)
vs=[];fs=[];nx=108;nq=64
for i in range(nx+1):
 x=-9.45+16.9*i/nx
 for j in range(nq):vs.append(surf(x,2*pi*j/nq))
for i in range(nx):
 for j in range(nq):a=i*nq+j;fs.append((a,i*nq+(j+1)%nq,(i+1)*nq+(j+1)%nq,a+nq))
fs.extend([tuple(range(nq-1,-1,-1)),tuple(nx*nq+j for j in range(nq))])
body=mesh('Blended chined fuselage',vs,fs,paint)
canw=[(-6.64,.01),(-6.35,.32),(-5.90,.48),(-5.20,.54),(-4.50,.53),(-3.80,.40),(-3.4,.01)]
canz=[(-6.64,2.66),(-6.35,2.99),(-5.90,3.27),(-5.2,3.43),(-4.5,3.40),(-3.80,3.15),(-3.4,2.76)]
poly=[(x,s*interp(canw,x)) for s in [-1,1] for x in ([-6.64+i*3.24/32 for i in range(33)] if s==-1 else [-3.4-i*3.24/32 for i in range(33)])]
cut(body,prism('Cockpit cutter',poly,2.26,4.2))
# Intake mouths are cut into the body before the recessed ducts are fitted.
for side,s in [('L',-1),('R',1)]:
 outline=[(-4.40,s*.80,2.34),(-3.85,s*1.94,2.25),(-3.66,s*1.53,1.23),(-4.06,s*.64,1.28)]
 back=[(-2.15,s*.80,2.18),(-2.15,s*1.65,2.13),(-2.15,s*1.47,1.36),(-2.15,s*.75,1.38)]
 front=[(x-.35,y,z) for x,y,z in outline]
 cutter=mesh('Intake cutter',front+back,[(3,2,1,0),(4,5,6,7)]+[(j,(j+1)%4,(j+1)%4+4,j+4) for j in range(4)],None,smooth=False);cut(body,cutter)
 center=sum((Vector(p) for p in outline),Vector())/4
 inner=[tuple(center+(Vector(p)-center)*.89) for p in outline]
 v=outline+inner+back;f=[]
 for j in range(4):f.extend([(j,(j+1)%4,(j+1)%4+4,j+4),(j+4,(j+1)%4+4,(j+1)%4+8,j+8)])
 ob=mesh('Angular inlet lip and recessed duct '+side,v,f,edge,smooth=False);ob.data.materials.append(dark)
 for p in ob.data.polygons:
  if p.index%2:p.material_index=1
 mesh('Intake depth '+side,back,[(0,1,2,3)],black,smooth=False)
 slab('Intake splitter '+side,[(-4.49,s*.76,2.35),(-4.15,s*.61,1.24),(-3.25,s*.70,1.28),(-3.25,s*.84,2.28)],.025,edge,axis='Y')
# Main and side bays are real openings in the lower fuselage.
cut(body,box('Main bay cutter',(-.48,0,1.02),(4.28,2.25,1.96),None,bev=0))
for s in [-1,1]:cut(body,box('Side bay cutter',(-.45,s*1.86,1.67),(3.95,1.28,.65),None,bev=0))
cut(body,box('Nose gear cutter',(-5.46,0,1.0),(1.80,.70,1.90),None,bev=0))
for s in [-1,1]:cut(body,prism('Main gear cutter',[(2.05,s*1.76),(3.83,s*1.76),(3.66,s*.99),(2.18,s*.99)],.25,1.77,None))
assign_atlas(body);body.data.materials.append(radome)
for p in body.data.polygons:
 if sum(body.data.vertices[v].co.x for v in p.vertices)/len(p.vertices)<-6.65:p.material_index=1
tube('Radome seam',[surf(-6.65,2*pi*j/80) for j in range(81)],.0045,dark)

# Broad diamond-planform wings with thin airfoil sections and separate control surfaces.
def wing_y(y):
 le=-1.10+(y-2.10)/4.68*4.38
 stations=[(1.95,6.34),(2.10,6.30),(4.6,5.65),(5.94,5.22),(6.78,4.40)]
 te=stations[-1][1]
 for (ya,xa),(yb,xb) in zip(stations,stations[1:]):
  if ya<=y<=yb:te=xa+(xb-xa)*(y-ya)/(yb-ya);break
 return le,te
def wingpatch(name,s,y0,y1,c0,c1,part,ny=16,nc=10):
 vs=[];uv=[];fs=[]
 for sg in [1,-1]:
  for i in range(ny+1):
   y=y0+(y1-y0)*i/ny;le,te=wing_y(y);ch=te-le
   for j in range(nc+1):
    f=c0+(c1-c0)*j/nc;x=le+ch*f;ht=5*.035*ch*(.2969*sqrt(max(0,f))-.126*f-.3516*f*f+.2843*f**3-.1036*f**4)
    p=(x,s*y,2.20-.018*(y-2.1)+sg*max(.002,ht));vs.append(p);uv.append(atlas(p,sg>0))
 n=(ny+1)*(nc+1)
 for k in range(2):
  for i in range(ny):
   for j in range(nc):a=k*n+i*(nc+1)+j;fs.append((a,a+1,a+nc+2,a+nc+1))
 for i in range(ny):
  for j in [0,nc]:a=i*(nc+1)+j;b=(i+1)*(nc+1)+j;fs.append((a,b,b+n,a+n))
 for i in [0,ny]:
  for j in range(nc):a=i*(nc+1)+j;fs.append((a,a+1,a+1+n,a+n))
 return mesh(name,vs,fs,paint,part,uv)
for side,s in [('L',-1),('R',1)]:
 for label,y0,y1 in [('Inner',1.95,4.55),('Outer',4.56,6.78)]:
  wingpatch('Fixed wing '+label+' '+side,s,y0,y1,.15,.75,'Root')
  wingpatch('Leading edge flap '+label+' '+side,s,y0,y1,0,.148,'Leading_Edge_'+side,nc=5)
  wingpatch('Trailing control '+label+' '+side,s,y0,y1,.753,1,('Flap_' if label=='Inner' else 'Aileron_')+side,nc=6)
 pts=[(5.90,s*1.52,2.10),(7.38,s*4.42,2.08),(8.72,s*4.42,2.08),(9.45,s*2.83,2.10),(8.28,s*1.52,2.10)]
 slab('Diamond stabilator '+side,pts,.075,paint,'Stabilator_'+side,uvfn=lambda p,sg:atlas(p,sg>0))
 cyl('Stabilator bearing',(7.10,s*1.4,2.10),(7.10,s*1.85,2.10),.08,nozzle,'Stabilator_'+side,n=16)
 sphere('Navigation lens '+side,(3.7,s*6.76,2.15),(.075,.018,.018),red if s<0 else green,segments=12,rings=6)
def finpt(x,z,s):return (x,s*(1.40+.53*(z-2.55)),z)
def finuv(p,sg):return ((p[0]-3.3)/5.4,(p[2]-2.38)/2.7)
for side,s in [('L',-1),('R',1)]:
 slab('Canted fin '+side,[finpt(x,z,s) for x,z in [(4.0,2.55),(5.35,5.08),(6.62,5.08),(6.35,4.90),(7.71,2.55)]],.075,tailmat,axis='Y',uvfn=finuv)
 slab('Rudder '+side,[finpt(x,z,s) for x,z in [(6.38,4.88),(6.66,4.96),(8.23,2.55),(7.74,2.55)]],.055,tailmat,'Rudder_'+side,axis='Y',uvfn=finuv)
 slab('Fin root fairing '+side,[finpt(x,z,s) for x,z in [(3.65,2.54),(4.35,2.83),(7.72,2.75),(8.28,2.50)]],.16,radome,axis='Y')

# Two-dimensional rectangular nozzles: separate upper/lower feather panels and deep ducts.
for side,s in [('L',-1),('R',1)]:
 cy=s*.90;cz=2.08;part='Nozzle_'+side
 for sign in [-1,1]:
  for j in range(8):
   y0=cy-.73+j*1.46/8;y1=y0+1.46/8-.006
   pts=[(7.40,y0,cz+sign*.43),(7.40,y1,cz+sign*.43),(8.72-(.11 if j%2 else 0),y1,cz+sign*.27),(8.72-(0 if j%2 else .11),y0,cz+sign*.27)]
   slab('Nozzle feather '+side,pts,.025,nozzle,part)
   tube('Nozzle reinforcement',[(7.48,(y0+y1)/2,cz+sign*.447),(8.48,(y0+y1)/2,cz+sign*.31)],.008,metal,part)
 for sy in [-1,1]:
  slab('Nozzle side wall '+side,[(7.38,cy+sy*.75,cz-.43),(7.38,cy+sy*.75,cz+.43),(8.70,cy+sy*.68,cz+.26),(8.70,cy+sy*.68,cz-.26)],.035,nozzle,part,axis='Y')
 back=[(7.39,cy-.66,cz-.35),(7.39,cy+.66,cz-.35),(7.39,cy+.66,cz+.35),(7.39,cy-.66,cz+.35)]
 front=[(8.68,cy-.65,cz-.25),(8.68,cy+.65,cz-.25),(8.68,cy+.65,cz+.25),(8.68,cy-.65,cz+.25)]
 mesh('Nozzle dark inner walls '+side,back+front,[(j,(j+1)%4,(j+1)%4+4,j+4) for j in range(4)],dark,part,smooth=False)
 mesh('Nozzle deep shadow '+side,back,[(0,1,2,3)],black,part,smooth=False)
 for k in range(5):box('Afterburner liner ridge',(7.6+k*.16,cy,cz-.31+k*.012),(.018,1.25,.012),metal,part,bev=0)
slab('Center aft sting',[(7.05,-.16,2.2),(8.85,-.12,2.16),(9.0,0,2.15),(8.85,.12,2.16),(7.05,.16,2.2)],.18,radome)

# Single-piece gold canopy and a compact, non-interactive cockpit.
def canopypt(x,q):
 base=2.64+(x+6.64)/3.24*.12
 return (x,interp(canw,x)*cos(q),base+(interp(canz,x)-base)*sin(q))
vs=[];uv=[];fs=[];nx=40;nq=32
for i in range(nx+1):
 x=-6.64+3.24*i/nx
 for j in range(nq+1):vs.append(canopypt(x,pi*j/nq));uv.append((i/nx,j/nq))
for i in range(nx):
 for j in range(nq):a=i*(nq+1)+j;fs.append((a,a+1,a+nq+2,a+nq+1))
mesh('Gold bubble canopy',vs,fs,glass,'Canopy',uv)
for q in [0,pi]:
 pts=[canopypt(-6.64+3.24*i/64,q) for i in range(65)]
 tube('Canopy lower frame',pts,.025,edge,'Canopy')
 tube('Cockpit fixed seal',[(x,y,z-.022) for x,y,z in pts],.017,black)
box('Cockpit tub',(-5.0,0,2.33),(2.7,.92,.14),black,bev=.08)
cx=-4.70
box('Ejection seat pan',(cx,0,2.52),(.55,.45,.12),seatmat,bev=.045)
ob=box('Ejection seat shell',(cx+.22,0,2.86),(.15,.46,.69),dark,bev=.035);ob.rotation_euler.y=.23
ob=box('Seat cushion',(cx+.12,0,2.85),(.12,.37,.47),seatmat,bev=.035);ob.rotation_euler.y=.23
box('Seat headrest',(cx+.30,0,3.16),(.22,.32,.18),black,bev=.035)
for s in [-1,1]:
 cyl('Seat rail',(cx+.10,s*.24,2.38),(cx+.32,s*.24,3.21),.017,metal,n=12)
 tube('Harness',[(cx+.14,s*.12,3.04),(cx+.05,s*.16,2.80),(cx-.17,s*.15,2.58)],.013,edge)
 box('Side console',(-5.05,s*.36,2.54),(1.1,.16,.17),dark,bev=.025)
 for k in range(7):box('Console switch',(-5.48+k*.13,s*.37,2.635),(.026,.025,.012),white,bev=0)
box('Instrument coaming',(-5.66,0,2.81),(.42,.81,.16),black,bev=.055)
box('Instrument panel',(-5.45,0,2.64),(.04,.76,.35),dark,bev=.018)
for y,z,w,h in [(0,2.66,.32,.21),(-.27,2.66,.18,.18),(.27,2.66,.18,.18),(0,2.84,.22,.09)]:
 box('Display bezel',(-5.42,y,z),(.012,w+.026,h+.025),black,bev=.005)
 box('Display glass',(-5.411,y,z),(.005,w,h),screen,bev=0)
 for k in range(4):box('Display button',(-5.402,y-w*.4+k*w*.27,z-h*.58),(.006,.016,.012),white,bev=0)
cyl('Side stick',(-4.97,.36,2.62),(-4.96,.36,2.81),.025,black,n=12)
box('Throttle',(-5.06,-.36,2.69),(.11,.09,.07),black,bev=.016)
box('HUD base',(-5.76,0,2.93),(.22,.23,.07),dark,bev=.015)
ob=box('HUD combiner',(-5.72,0,3.06),(.013,.27,.20),glass,bev=.005);ob.rotation_euler.y=-.20
for s in [-1,1]:
 textmesh('122',(-6.95,s*.50,2.08),.14,(pi/2,0,pi if s>0 else 0))
 textmesh('RESCUE',(-5.76,s*.74,2.32),.065,(pi/2,0,pi if s>0 else 0))
 # Discrete flush formation-light strips; no external pylons in the clean configuration.
 tube('Forward formation light',[(-6.18,s*.70,2.20),(-5.70,s*.76,2.20)],.009,seatmat)
slab('Flush gun panel',[(-3.55,.82,2.66),(-3.25,1.02,2.62),(-2.85,.98,2.68),(-3.18,.78,2.72)],.012,dark)
slab('Refueling receptacle shadow',[(-2.65,-.24,2.755),(-2.12,-.24,2.755),(-1.92,0,2.755),(-2.12,.24,2.755),(-2.65,.24,2.755)],.012,black)
slab('Refueling door',[(-2.66,-.25,2.78),(-2.1,-.25,2.78),(-1.9,0,2.78),(-2.1,.25,2.78),(-2.66,.25,2.78)],.022,paint,'Refuel_Door',uvfn=lambda p,s:atlas(p))

# Interior bay ceilings, ribs, hydraulic details and eight individually detachable stores.
box('Main bay ceiling',(-.48,0,2.015),(4.24,2.22,.035),baymat,bev=0)
for s in [-1,1]:
 box('Main bay side wall',(-.48,s*1.10,1.64),(4.23,.035,.75),baymat,bev=0)
 box('Side bay inner wall',(-.45,s*1.24,1.67),(3.93,.035,.64),baymat,bev=0)
 box('Side bay ceiling',(-.45,s*1.56,2.01),(3.94,.65,.03),baymat,bev=0)
for x in [-2.60,1.65]:box('Main bay end wall',(x,0,1.64),(.03,2.24,.74),baymat,bev=0)
for x in [-2.2,-1.45,-.7,.05,.8,1.4]:
 box('Bay roof rib',(x,0,1.98),(.028,2.14,.045),metal,bev=.005)
 for s in [-1,1]:cyl('Bay hydraulic line',(x,s*1.05,1.40),(x,s*1.05,1.94),.012,white,n=8)
for side,s in [('L',-1),('R',1)]:
 for i,y in enumerate([.185,.555,.925]):
  part='Store_Main_'+side+str(i+1);radar_missile(-.45,s*y,1.67,part)
  box('Missile ejector rail',(-.45,s*y,1.94),(2.0,.08,.09),dark)
  for x in [-1.1,.25]:cyl('Missile mounting arm',(x,s*y,1.93),(x,s*y,1.78),.026,metal,n=10)
 infrared_missile(-.45,s*1.48,1.64,'Store_Side_'+side)
 box('Side missile launch rail',(-.4,s*1.31,1.65),(2.05,.10,.09),dark,'Side_Rail_'+side)
 # Alternating teeth on the front and rear main-door edges.
 outline=[(-2.61,s*1.105,1.26),(-2.61,s*.94,1.26),(-2.47,s*.80,1.26),(-2.61,s*.66,1.26),(-2.47,s*.52,1.26),(-2.61,s*.38,1.26),(-2.47,s*.24,1.26),(-2.61,s*.015,1.26),(1.65,s*.015,1.26),(1.51,s*.24,1.26),(1.65,s*.38,1.26),(1.51,s*.52,1.26),(1.65,s*.66,1.26),(1.51,s*.80,1.26),(1.65,s*.94,1.26),(1.65,s*1.105,1.26)]
 ob=slab('Main weapons bay door '+side,outline,.036,paint,'Main_Bay_Door_'+side,uvfn=lambda p,sg:atlas(p,False));ob.data.materials.append(baymat)
 for f in ob.data.polygons:
  if f.normal.z>0:f.material_index=1
 for x in [-1.9,.85]:box('Main door inner rib',(x,s*.56,1.295),(.045,.95,.035),metal,'Main_Bay_Door_'+side,bev=.005)
 pts=[(-2.45,s*1.92,2.02),(1.52,s*1.92,2.02),(1.64,s*1.50,1.43),(1.5,s*1.43,1.34),(-2.25,s*1.43,1.34),(-2.44,s*1.52,1.45)]
 slab('Side weapons bay door '+side,pts,.035,radome,'Side_Bay_Door_'+side,axis='Y')

# Three-wheel undercarriage, visible wells, separate doors and animated braces.
wheel('Nose wheel',(-5.38,0,.30),.30,.19,'Wheel_Nose')
cyl('Nose strut',(-5.15,0,1.64),(-5.24,0,.87),.065,white,'Gear_Nose',n=20)
cyl('Nose oleo',(-5.24,0,.90),(-5.32,0,.49),.038,chrome,'Gear_Nose',n=18)
for s in [-1,1]:cyl('Nose fork',(-5.30,s*.12,.57),(-5.38,s*.12,.30),.032,white,'Gear_Nose',n=14)
cyl('Nose axle',(-5.38,-.16,.30),(-5.38,.16,.30),.045,metal,'Gear_Nose',n=16)
tube('Nose brake hose',[(-5.16,.08,1.58),(-5.21,.1,1.0),(-5.34,.12,.55)],.009,black,'Gear_Nose')
box('Nose gear ceiling',(-5.46,0,1.97),(1.78,.68,.03),baymat,bev=0)
sphere('Nose landing light',(-5.27,-.07,1.10),(.054,.03,.054),white,'Gear_Nose',segments=14,rings=8)
for side,s in [('L',-1),('R',1)]:
 pts=[(-6.35,s*.35,1.68),(-4.56,s*.35,1.68),(-4.56,s*.35,1.335),(-6.35,s*.35,1.335)]
 slab('Nose gear door '+side,pts,.027,radome,'Door_Nose_'+side,axis='Y')
 part='Gear_Main_'+side;wp='Wheel_Main_'+side
 wheel('Main wheel '+side,(2.62,s*1.63,.43),.43,.28,wp)
 cyl('Main trunnion',(2.35,s*1.18,1.62),(2.46,s*1.39,1.08),.078,white,part,n=20)
 cyl('Main shock body',(2.46,s*1.39,1.08),(2.53,s*1.51,.74),.066,white,part,n=20)
 cyl('Main chrome oleo',(2.51,s*1.48,.83),(2.60,s*1.58,.44),.044,chrome,part,n=18)
 cyl('Main axle',(2.62,s*1.40,.43),(2.62,s*1.70,.43),.06,metal,part,n=16)
 tube('Main brake hose',[(2.36,s*1.28,1.59),(2.49,s*1.50,1.05),(2.59,s*1.76,.48)],.010,black,part)
 cyl('Torque link',(2.48,s*1.47,1.0),(2.70,s*1.54,.79),.018,dark,part,n=10)
 cyl('Torque link',(2.70,s*1.54,.79),(2.60,s*1.61,.50),.018,dark,part,n=10)
 box('Main gear well ceiling',(2.94,s*1.36,1.77),(1.76,.80,.03),baymat,bev=0)
 slab('Main gear door '+side,[(2.07,s*1.73,1.50),(3.81,s*1.73,1.50),(3.64,s*1.73,.755),(2.20,s*1.73,.755)],.035,radome,'Door_Main_'+side,axis='Y')
 for name,aa,bb,gear in [('Brace_Main_'+side,(3.55,s*1.18,1.66),(2.48,s*1.42,1.0),part),('Brace_Nose_'+side,(-4.63,s*.12,1.66),(-5.23,s*.12,.94),'Gear_Nose')]:
  bones[name]=(aa,'Root');bone_tails[name]=bb;brace_specs[name]=(aa,bb,gear)
  cyl(name,aa,bb,.024,metal,name,n=12)
cyl('Emergency arrestor hook',(6.45,0,1.64),(8.61,0,1.68),.032,dark,'Tailhook',n=14)
tube('Hook shoe',[(8.59,0,1.68),(8.73,0,1.63),(8.80,0,1.69)],.042,metal,'Tailhook')
print('RAPTOR GEOMETRY',len(meshes),flush=True)
exec(compile((BASE/'source'/'finish_asset.py').read_text(),str(BASE/'source'/'finish_asset.py'),'exec'))
