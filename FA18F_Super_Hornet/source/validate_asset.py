"""Validate exported glTF buffers, skinning, triangles, textures and animation clocks."""
from pathlib import Path
import numpy as np,json,struct
BASE=Path(__file__).resolve().parents[1]
comp={5126:np.float32,5125:np.uint32,5123:np.uint16,5121:np.uint8,5122:np.int16,5120:np.int8}
dims={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4,'MAT4':16}
report={}
for file in sorted(BASE.glob('*.glb')):
 data=file.read_bytes();magic,version,length=struct.unpack_from('<4sII',data)
 assert magic==b'glTF' and version==2 and length==len(data)
 chunks={};off=12
 while off<len(data):
  size,typ=struct.unpack_from('<I4s',data,off);chunks[typ]=data[off+8:off+8+size];off+=8+size
 g=json.loads(chunks[b'JSON']);binary=chunks[b'BIN\0']
 def read(idx):
  a=g['accessors'][idx];v=g['bufferViews'][a['bufferView']];dt=np.dtype(comp[a['componentType']]);n=dims[a['type']]
  offset=v.get('byteOffset',0)+a.get('byteOffset',0);stride=v.get('byteStride',dt.itemsize*n)
  return np.ndarray((a['count'],n),dtype=dt,buffer=binary,offset=offset,strides=(stride,dt.itemsize)).copy()
 tri=0;deg=0;positions=[];uv_present=True
 for mesh in g['meshes']:
  for p in mesh['primitives']:
   attr=p['attributes'];v=read(attr['POSITION']);assert np.isfinite(v).all();positions.append(v)
   f=read(p['indices']).reshape(-1,3);assert f.max()<len(v);tri+=len(f)
   areas=np.linalg.norm(np.cross(v[f[:,1]]-v[f[:,0]],v[f[:,2]]-v[f[:,0]]),axis=1)*.5
   deg+=int(np.count_nonzero(areas<1e-10))
   if 'NORMAL' in attr:assert np.isfinite(read(attr['NORMAL'])).all()
   if 'TEXCOORD_0' in attr:assert np.isfinite(read(attr['TEXCOORD_0'])).all()
   else:uv_present=False
   if 'WEIGHTS_0' in attr:
    weights=read(attr['WEIGHTS_0']);assert np.allclose(weights.sum(axis=1),1,atol=.001)
    joints=read(attr['JOINTS_0']);assert joints.max()<max(len(s['joints']) for s in g['skins'])
 for im in g.get('images',[]):assert 'bufferView' in im
 for a in g.get('animations',[]):
  for sam in a['samplers']:
   t=read(sam['input']).reshape(-1);assert np.all(np.diff(t)>0);assert np.isfinite(read(sam['output'])).all()
 assert deg==0,(file.name,deg)
 p=np.vstack(positions)
 report[file.name]={'triangles':tri,'degenerate_triangles':deg,'meshes':len(g['meshes']),'materials':len(g.get('materials',[])),'skins':len(g.get('skins',[])),'animations':[a['name'] for a in g.get('animations',[])],'mesh_position_bounds_min':p.min(axis=0).tolist(),'mesh_position_bounds_max':p.max(axis=0).tolist(),'all_textures_embedded':True,'finite_positions_normals_uvs':True,'all_meshes_have_uvs':uv_present,'valid_index_ranges':True,'normalized_skin_weights':True}
print(json.dumps(report,indent=2));(BASE/'validation_report.json').write_text(json.dumps(report,indent=2))
