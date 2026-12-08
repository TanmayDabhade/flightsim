"""Authored UV textures for the revised visual asset; no third-party textures."""
from PIL import Image, ImageDraw, ImageFont, ImageFilter
import numpy as np, math
from pathlib import Path
OUT=Path(__file__).resolve().parents[1]/'textures';OUT.mkdir(exist_ok=True)
rng=np.random.default_rng(1642)
F='/workspace/scratch/ed52abede975/.tools/blender/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed.ttf'
FB='/workspace/scratch/ed52abede975/.tools/blender/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf'
def font(n,b=False):return ImageFont.truetype(FB if b else F,n)
def noise(w,h,base):
 cloud=Image.fromarray(rng.integers(100,156,(max(2,h//64),max(2,w//64)),dtype='uint8')).resize((w,h),Image.Resampling.BICUBIC).filter(ImageFilter.GaussianBlur(12))
 a=np.asarray(cloud).astype(float)/18-7
 return Image.fromarray(np.clip(np.array(base)[None,None,:]+a[:,:,None],0,255).astype('uint8')),Image.new('L',(w,h),128)
def line(d,hd,pts,width=1,col=(65,74,84)):
 d.line(pts,fill=col,width=width);hd.line(pts,fill=108,width=width)
def panel(d,hd,rect,r=6,col=(73,83,93)):
 d.rounded_rectangle(rect,r,outline=col,width=1);hd.rounded_rectangle(rect,r,outline=105,width=2)
 x0,y0,x1,y1=rect
 for x,y in [(x0+5,y0+5),(x1-5,y0+5),(x1-5,y1-5),(x0+5,y1-5)]:d.ellipse((x-1,y-1,x+1,y+1),fill=col)
def star(d,cx,cy,r,col=(55,63,71),bg=(130,140,149)):
 d.ellipse((cx-r,cy-r,cx+r,cy+r),fill=col);d.rectangle((cx-r*1.9,cy-r*.32,cx+r*1.9,cy+r*.32),fill=col)
 pts=[(cx+math.sin(i*math.pi/5)*(r*.93 if i%2==0 else r*.37),cy-math.cos(i*math.pi/5)*(r*.93 if i%2==0 else r*.37)) for i in range(10)]
 d.polygon(pts,fill=bg)
 for s in [-1,1]:
  x=cx+s*r*1.46;d.rectangle((x-r*.32,cy-r*.15,x+r*.32,cy+r*.15),fill=bg)
def finish(name,im,hm):
 im.save(OUT/(name+'_BaseColor.png'),optimize=True)
 hm=hm.filter(ImageFilter.GaussianBlur(.45));hh=np.asarray(hm).astype(float)/255
 gy,gx=np.gradient(hh);n=np.dstack((-gx*2,gy*2,np.ones_like(gx)));n/=np.linalg.norm(n,axis=2)[...,None]
 Image.fromarray(((n*.5+.5)*255).astype('uint8')).save(OUT/(name+'_Normal.png'),optimize=True)
 small=hm.resize((max(256,im.width//4),max(128,im.height//4)),Image.Resampling.BILINEAR)
 rough=np.clip(178+(128-np.asarray(small).astype(float))*.12,0,255).astype('uint8')
 Image.fromarray(rough).save(OUT/(name+'_Roughness.png'),optimize=True)
# Cylindrical unwrap with a dark upper fuselage and lighter forward airframe.
w,h=4096,2048;im,hm=noise(w,h,(137,146,154))
a=np.asarray(im).astype(float);xx=np.linspace(-6.70,6.36,w)[None,:];th=np.arange(h)[:,None]/h*math.pi*2
upper=np.clip((np.cos(th)-.02)*2.5,0,1);aft=np.clip((xx+1.2)/.7,0,1)
a-=upper[:,:,None]*aft[:,:,None]*np.array([66,67,66]);a+=np.clip(-np.cos(th),0,1)[:,:,None]*np.array([5,5,4])
im=Image.fromarray(np.clip(a,0,255).astype('uint8'));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def fx(x):return int((x+6.7)/13.06*w)
for x in [-4.65,-3.92,-2.85,-1.3,-.1,1.25,2.8,4.35,5.45,6.12]:line(d,hd,[(fx(x),0),(fx(x),h)],1,(79,89,99))
for v in [.13,.24,.37,.63,.76,.87]:line(d,hd,[(fx(-4.55),int(v*h)),(w,int(v*h))],1,(82,92,103))
for row in [410,1390,700,1120]:
 for x in [-2.1,-.35,1.1,2.8,4.5]:
  px=fx(x);panel(d,hd,(px,row,px+160,row+95),7)
  d.text((px+15,row+16),'ACCESS',font=font(10),fill=(78,86,94))
  d.text((px+15,row+33),'CAUTION · NO STEP',font=font(9),fill=(78,86,94))
for row in [480,1510]:
 star(d,fx(3.45),row,43)
 px=fx(-4.18);d.line([(px,row+35),(px+130,row+35),(px+150,row+17),(px+130,row),(px,row),(px,row+35)],fill=(71,80,88),width=2)
 d.text((px+12,row+9),'RESCUE',font=font(17,b=True),fill=(71,80,88))
 d.text((fx(-4.17),row+96),'0412',font=font(32,b=True),fill=(62,71,82))
 d.text((fx(-3.35),row+80),'WARNING',font=font(11,b=True),fill=(78,86,94))
 for k in range(4):d.text((fx(-3.35),row+98+k*10),'EJECTION SEAT · GROUND SERVICE',font=font(7),fill=(77,85,93))
# Refuelling receptacle crossing the upper UV seam.
for edge in [0,h]:
 panel(d,hd,(fx(-.45),edge-92,fx(.55),edge+92),20,col=(56,66,76))
 d.line([(fx(-.35),edge-65),(fx(.4),edge-65)],fill=(151,157,162),width=4)
for x in range(fx(-4.5),w-20,28):
 for row in [270,490,755,1293,1558,1778]:d.ellipse((x,row,x+1,row+1),fill=(92,101,111))
finish('Fuselage',im,hm)
# Four non-overlapping wing UV quadrants: upper left/right above, lower below.
w=h=2048;im,hm=noise(w,h,(72,82,94));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
d.rectangle((0,1024,2048,2048),fill=(143,153,162))
def wxy(x,y,side,top):return (int((x+.6)/5*1024)+(1024 if side=='R' else 0),int((1-(abs(y)/5*.5+(.5 if top else 0)))*2048))
for side in ['L','R']:
 for top in [True,False]:
  col=(65,77,90) if top else (101,113,124)
  for y in [1.8,2.7,3.55,4.42]:line(d,hd,[wxy(.0,y,side,top),wxy(3.78,y,side,top)],1,col)
  line(d,hd,[wxy(3.04,1.3,side,top),wxy(3.04,4.8,side,top)],2,col)
  line(d,hd,[wxy(.48,1.3,side,top),wxy(2.78,4.8,side,top)],1,col)
  for x,y in [(1.3,2.0),(2.4,3.05),(3.4,4.0)]:
   px,py=wxy(x,y,side,top);panel(d,hd,(px,py,px+65,py+36),4,col)
   d.text((px+5,py+10),'NO STEP',font=font(9),fill=col)
  if (side=='L' and top) or (side=='R' and not top):
   px,py=wxy(2.62,3.25,side,top);star(d,px,py,43,col,(126,137,148) if top else (165,174,180))
finish('Wings',im,hm)
# Side-projected fin markings, representative USAF livery.
w=h=1024;im,hm=noise(w,h,(128,139,150));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def txy(x,z):return ((x-3)/4.6*1024,(1-(z-2.35)/2.53)*1024)
for z in [2.65,3.05,3.55,4.15,4.65]:line(d,hd,[txy(3,z),txy(7.6,z)],1,(91,103,115))
line(d,hd,[txy(5.75,2.45),txy(6.86,4.78)],2,(76,88,99))
p0=txy(6.0,4.69);p1=txy(7.5,4.57);d.rectangle((p0[0],p0[1],p1[0],p1[1]),fill=(119,48,44))
d.text(txy(5.55,3.95),'SP',font=font(138,True),fill=(51,63,76))
d.text(txy(5.51,3.25),'AF',font=font(30,True),fill=(51,63,76));d.text(txy(5.51,3.08),'91',font=font(34,True),fill=(51,63,76))
d.text(txy(5.93,3.25),'412',font=font(76,True),fill=(51,63,76))
finish('Tail',im,hm)
im,hm=noise(1024,512,(149,157,164));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
for x in [200,510,790]:line(d,hd,[(x,0),(x,512)],1,(105,114,124))
for x in [300,610]:
 d.text((x,245),'NO STEP',font=font(12),fill=(80,91,101));d.text((x,265),'GROUND SERVICE',font=font(8),fill=(80,91,101))
finish('Stores',im,hm)
print('Textures ready',sum(p.stat().st_size for p in OUT.glob('*.png')))
