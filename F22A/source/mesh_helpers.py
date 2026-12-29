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

# Visual missile shapes, assigned to separate rigid mesh parts by the builder.
def radar_missile(cx,y,z,part):
 r=.089
 store_body('AIM-120 style missile',cx,y,z,3.66,r,[(-.5,.015),(-.46,.46),(-.36,.95),(-.33,1),(.47,1),(.5,.86)],storemat,part)
 store_body('Ceramic radome',cx-1.515,y,z,.63,r,[(-.5,.018),(-.22,.51),(.5,.98)],white,part)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('AMRAAM main fin',cx,y,z,[(-.4,r),(.14,.20),(.57,.20),(.56,r)],a,storemat,part)
  radial_fin('AMRAAM tail fin',cx,y,z,[(1.08,r),(1.38,.17),(1.78,.17),(1.77,r)],a,storemat,part)
 for x,mat in [(cx-.82,yellow),(cx+.74,brown)]:band('Missile band',x,y,z,r*1.012,mat,part,.035)
def infrared_missile(cx,y,z,part):
 r=.063
 store_body('AIM-9X style missile',cx,y,z,3.02,r,[(-.5,.25),(-.46,.83),(-.42,1),(.49,1),(.5,.87)],storemat,part)
 sphere('IR seeker',(cx-1.51,y,z),(.050,.054,.054),glass,part,segments=16,rings=8)
 for a in [pi/4,3*pi/4,5*pi/4,7*pi/4]:
  radial_fin('IR forward fin',cx,y,z,[(-1.11,r),(-1.08,.13),(-.87,.13),(-.82,r)],a,dark,part)
  radial_fin('IR aft fin',cx,y,z,[(1.08,r),(1.27,.18),(1.48,.18),(1.48,r)],a,storemat,part)
 for x,mat in [(cx-.60,yellow),(cx+.57,brown)]:band('IR missile band',x,y,z,r*1.012,mat,part)
