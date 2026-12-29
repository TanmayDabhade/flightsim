"""Original F-22-inspired gray camouflage and surface maps. No photo textures."""
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont,ImageFilter
import numpy as np, math
OUT=Path(__file__).resolve().parents[1]/'textures';OUT.mkdir(exist_ok=True)
rng=np.random.default_rng(2206)
FONT='/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf'
def font(n):return ImageFont.truetype(FONT,n)
def finish(name,im,hm,rough=158):
 im.save(OUT/(name+'_BaseColor.png'),optimize=True)
 a=np.asarray(hm.filter(ImageFilter.GaussianBlur(.5))).astype(float)/255
 gy,gx=np.gradient(a);n=np.dstack((-gx*1.7,gy*1.7,np.ones_like(gx)));n/=np.linalg.norm(n,axis=2)[...,None]
 Image.fromarray(((n*.5+.5)*255).astype('uint8')).save(OUT/(name+'_Normal.png'),optimize=True)
 a=np.asarray(hm.resize((im.width//4,im.height//4))).astype(float)
 Image.fromarray(np.clip(rough+(128-a)*.2,0,255).astype('uint8')).save(OUT/(name+'_Roughness.png'),optimize=True)
def star(d,x,y,r,col=(83,92,100),bg=(151,158,163)):
 d.ellipse((x-r,y-r,x+r,y+r),fill=col);d.rectangle((x-r*1.9,y-r*.27,x+r*1.9,y+r*.27),fill=col)
 d.polygon([(x+math.sin(i*math.pi/5)*(r if i%2==0 else r*.39),y-math.cos(i*math.pi/5)*(r if i%2==0 else r*.39)) for i in range(10)],fill=bg)
 for s in [-1,1]:d.rectangle((x+s*r*1.45-r*.31,y-r*.12,x+s*r*1.45+r*.31,y+r*.12),fill=bg)
W=H=4096
cloud=Image.fromarray(rng.integers(112,144,(64,64),dtype='uint8')).resize((W,H),Image.Resampling.BICUBIC).filter(ImageFilter.GaussianBlur(4))
a=np.asarray(cloud).astype(float)/8-16
im=Image.fromarray(np.clip(np.array([143,151,158])+a[:,:,None],0,255).astype('uint8'))
hm=Image.new('L',(W,H),128);d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def p(x,y,top=True):return ((x+9.45)/18.9*W,((6.78-y)/13.56+(0 if top else 1))*H/2)
def line(pts,top=True,col=(121,132,141),w=2):
 pp=[p(x,y,top) for x,y in pts];d.line(pp,fill=col,width=w);hd.line(pp,fill=114,width=max(1,w//2))
# Softly bounded, large camouflage panels follow the blended planform.
mask=Image.new('L',(W,H));md=ImageDraw.Draw(mask)
for s in [-1,1]:
 for poly in [[(-3.4,.5),(-2.0,1.65),(.2,1.9),(2.7,4.8),(4.3,5.6),(4.85,4.1),(4.3,2.1),(6.7,1.7),(6.9,.5)],[(5.9,1.8),(7.65,3.9),(8.5,3.9),(8.6,2.3),(7.5,1.4)]]:
  md.polygon([p(x,s*y) for x,y in poly],fill=200)
md.polygon([p(x,y) for x,y in [(-4.5,-.55),(-3.2,-.73),(-.5,-.68),(2.8,-.50),(4.2,0),(2.8,.50),(-.5,.68),(-3.2,.73),(-4.5,.55)]],fill=120)
mask=mask.filter(ImageFilter.GaussianBlur(18));base=np.asarray(im).astype(float);m=np.asarray(mask).astype(float)/255
base-=m[:,:,None]*np.array([52,52,50]);im=Image.fromarray(base.clip(0,255).astype('uint8'));d=ImageDraw.Draw(im)
for top in [True,False]:
 for s in [-1,1]:
  # Pale edge treatments and trailing-edge seams.
  line([(-1.1,s*2.1),(3.28,s*6.78),(4.40,s*6.78),(5.22,s*5.94),(6.30,s*2.08)],top,(170,177,182),18)
  line([(-.65,s*2.12),(3.60,s*6.65)],top,(103,115,125),2)
  line([(4.44,s*2.10),(4.45,s*4.60),(4.22,s*6.60)],top,(97,109,119),2)
  line([(5.90,s*1.52),(7.38,s*4.42),(8.72,s*4.42),(9.45,s*2.83),(8.28,s*1.52)],top,(170,177,182),15)
  for x,y in [(1.35,2.20),(2.80,3.4),(3.72,5.3),(4.1,2.50),(6.55,1.5)]:
   poly=[(x-.15,s*(y-.12)),(x+.16,s*(y-.12)),(x+.25,s*y),(x+.16,s*(y+.12)),(x-.15,s*(y+.12)),(x-.25,s*y),(x-.15,s*(y-.12))]
   line(poly,top,(123,136,145),2)
  # Subtle station seams across the spine and lower body.
  for x in [-6.6,-4.0,-2.75,-.7,1.4,3.5,5.7,7.1]:
   line([(x,s*.66),(x+.12,s*.83),(x,s*1.0),(x+.12,s*1.15),(x,s*1.3)],top,(124,136,145),2)
  for y in [.4,1.2,1.65]:line([(-2.8,s*y),(5.8,s*y)],top,(128,138,147),1)
  if (top and s==-1) or (not top and s==1):
   x,y=p(3.60,s*5.15,top);star(d,x,y,44,(90,103,114),(151,161,169))
  x,y=p(3.98,s*6.12,top);d.text((x,y),'NO STEP',font=font(12),fill=(101,114,125))
  line([(4.14,s*5.8),(4.14,s*6.35)],top,(182,185,151),7)
for s in [-1,1]:
 for x in [.25,1.4,2.55]:
  pp=[(x+i*.12,s*(.48 if i%2==0 else .62)) for i in range(9)]
  line(pp,True,(156,166,175),3)
finish('Airframe',im,hm,156)
# Fins use side projection for readable subdued USAF markings.
im=Image.new('RGB',(1024,1024),(123,134,143));hm=Image.new('L',(1024,1024),128);d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def tp(x,z):return ((x-3.3)/5.4*1024,(5.08-z)/2.7*1024)
d.polygon([tp(x,z) for x,z in [(4.1,2.4),(5.45,4.98),(6.60,4.98),(7.4,3.20),(6.0,2.4)]],fill=(109,121,131))
for pts in [[(4.0,2.55),(5.35,5.08),(6.62,5.08),(8.23,2.55)],[(6.3,4.90),(7.70,2.60)]]:
 d.line([tp(*q) for q in pts],fill=(174,183,190),width=14)
d.text(tp(5.58,4.36),'FF',font=font(105),fill=(61,75,89))
d.text(tp(5.72,3.88),'AF 05',font=font(27),fill=(71,85,97))
d.text(tp(5.71,3.66),'122',font=font(58),fill=(61,75,89))
d.text(tp(5.25,2.92),'1st FIGHTER WING',font=font(19),fill=(75,89,101))
d.line([tp(6.7,4.62),tp(6.82,4.36)],fill=(181,186,151),width=9)
finish('Tail',im,hm,160)
im=Image.new('RGB',(1024,512),(171,177,181));hm=Image.new('L',im.size,128);d=ImageDraw.Draw(im)
for x in [145,545,790]:d.line([(x,0),(x,512)],fill=(123,131,138),width=2)
d.text((280,180),'CAUTION',font=font(14),fill=(62,74,85));d.text((590,330),'HANDLE WITH CARE',font=font(12),fill=(74,85,94))
finish('Stores',im,hm,172)
print('Created three original PBR texture sets.',flush=True)
