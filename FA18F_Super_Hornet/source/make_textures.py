"""Authored UV textures for the revised visual asset; no third-party textures."""
from PIL import Image, ImageDraw, ImageFont, ImageFilter
import numpy as np, math
from pathlib import Path
OUT=Path(__file__).resolve().parents[1]/'textures';OUT.mkdir(exist_ok=True)
rng=np.random.default_rng(1642)
F='/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed.ttf'
FB='/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf'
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
# Fuselage: restrained two-tone gray, maintenance panels and low-visibility stencils.
w,h=4096,2048;im,hm=noise(w,h,(145,154,162));a=np.array(im).astype(float)
th=np.arange(h)[:,None]/h*math.pi*2;upper=np.clip(np.cos(th)*2,0,1)
a-=upper[:,:,None]*np.array([29,29,29]);im=Image.fromarray(a.clip(0,255).astype('uint8'));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def fx(x):return int((x+9.155)/17.31*w)
for x in [-6.9,-5.8,-4.7,-3.25,-1.65,.2,1.75,3.4,5,6.6,7.7]:line(d,hd,[(fx(x),0),(fx(x),h)],1,(92,102,111))
for v in [.13,.26,.40,.60,.74,.87]:line(d,hd,[(fx(-6.85),int(h*v)),(w,int(h*v))],1,(95,105,114))
for row in [345,700,1240,1600]:
 for x in [-4.4,-2.0,.6,2.65,4.7,6.3]:
  px=fx(x);panel(d,hd,(px,row,px+160,row+105),8,(88,100,110));d.text((px+15,row+17),'ACCESS',font=font(10),fill=(85,97,108))
finish('AirframePlain',im.copy(),hm.copy())
for row in [475,1500]:
 d.text((fx(-6.7),row-10),'103',font=font(61,True),fill=(54,65,76))
 d.text((fx(-.4),row+12),'NAVY',font=font(68,True),fill=(62,74,86))
 star(d,fx(2.8),row+35,43,(66,77,89),(143,152,161))
 d.text((fx(4.0),row+15),'VFA-103',font=font(31,True),fill=(65,77,89))
 px=fx(-5.75);py=row+105
 d.polygon([(px,py),(px+126,py),(px+148,py+15),(px+126,py+30),(px,py+30)],outline=(73,84,95),width=2)
 d.text((px+9,py+7),'RESCUE',font=font(16,True),fill=(70,81,92))
 for x in [-5.7,-3.6]:
  px=fx(x);d.polygon([(px,row-80),(px+18,row-50),(px-18,row-50)],outline=(145,78,72),width=2)
  d.text((px-21,row-45),'DANGER',font=font(9),fill=(94,100,105))
 # Pale green formation strip.
 d.rounded_rectangle((fx(-5.6),row+65,fx(-4.95),row+74),radius=3,fill=(179,186,148))
 d.rounded_rectangle((fx(5.3),row+90,fx(6.1),row+99),radius=3,fill=(179,186,148))
for x in range(fx(-6.8),w-10,24):
 for row in [290,524,770,1278,1524,1758]:d.point((x,row),fill=(87,101,114))
finish('Fuselage',im,hm)
# Four quadrants: top left / top right, bottom left / bottom right. Includes LE/TE seams.
w=h=2048;im,hm=noise(w,h,(119,130,141));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
d.rectangle((0,1024,2048,2048),fill=(149,158,167))
def wp(x,y,s,top):return ((x+.5)/6*1024+(1024 if s>0 else 0),(1-(y/7*.5+(.5 if top else 0)))*2048)
for s in [-1,1]:
 for top in [True,False]:
  col=(81,94,108) if top else (104,116,128)
  for y in [2.25,3.4,4.66,5.7,6.4]:line(d,hd,[wp(-.4,y,s,top),wp(5,y,s,top)],1,col)
  line(d,hd,[wp(.85,1.6,s,top),wp(2.92,6.7,s,top)],1,col)
  line(d,hd,[wp(3.5,1.6,s,top),wp(3.96,6.7,s,top)],2,col)
  for x,y in [(1.2,2.0),(2.4,3.0),(3.2,5.0),(3.5,6.1)]:
   px,py=wp(x,y,s,top);panel(d,hd,(px,py,px+68,py+45),5,col);d.text((px+7,py+15),'NO STEP',font=font(9),fill=col)
  if (s==-1 and top) or (s==1 and not top):
   px,py=wp(3.20,5.75,s,top);star(d,px,py,40,col,(155,163,171))
  if top:
   px,py=wp(3.0,6.43,s,top);d.text((px,py),'103',font=font(40,True),fill=(63,76,89))
finish('Wings',im,hm)
# Fin side projection: charcoal tail, yellow tip, restrained Jolly Rogers-inspired graphic.
w=h=1024;im,hm=noise(w,h,(34,39,45));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
def tp(x,z):return ((x-3.2)/5.4*1024,(1-(z-2.25)/2.63)*1024)
d.rectangle((0,0,1024,67),fill=(198,158,48))
for z in [2.7,3.25,3.85,4.48]:line(d,hd,[tp(3.2,z),tp(8.6,z)],1,(57,65,73))
d.text(tp(6.50,4.54),'AG',font=font(115,True),fill=(201,208,212))
# Skull and crossed bones, authored shape.
cx,cy=tp(6.35,3.60);rr=62
for s in [-1,1]:
 d.line([(cx-115,cy+s*100),(cx+115,cy-s*100)],fill=(198,204,208),width=13)
 for xx,yy in [(cx-115,cy+s*100),(cx+115,cy-s*100)]:d.ellipse((xx-13,yy-13,xx+13,yy+13),fill=(198,204,208))
d.ellipse((cx-rr,cy-rr*1.3,cx+rr,cy+rr*.5),fill=(210,214,217));d.rounded_rectangle((cx-rr*.6,cy,cx+rr*.6,cy+rr*.9),radius=10,fill=(210,214,217))
for s in [-1,1]:d.ellipse((cx+s*rr*.38-17,cy-25,cx+s*rr*.38+17,cy+5),fill=(35,40,47))
d.polygon([(cx,cy+4),(cx-10,cy+22),(cx+10,cy+22)],fill=(35,40,47))
for dx in [-23,-8,8,23]:d.line([(cx+dx,cy+35),(cx+dx,cy+54)],fill=(35,40,47),width=3)
d.text(tp(5.15,2.86),'VFA-103',font=font(28,True),fill=(190,198,203))
d.text(tp(5.9,2.61),'SUPER HORNET',font=font(16),fill=(171,181,188))
finish('Tail',im,hm)
im,hm=noise(1024,512,(157,165,172));d=ImageDraw.Draw(im);hd=ImageDraw.Draw(hm)
for x in [180,550,790]:line(d,hd,[(x,0),(x,512)],1,(105,116,126))
for x in [300,640]:
 d.text((x,245),'NO STEP',font=font(13),fill=(80,94,105));d.text((x,265),'GROUND HANDLING',font=font(8),fill=(80,94,105))
finish('Stores',im,hm)
print('Created Super Hornet PBR texture sets',sum(p.stat().st_size for p in OUT.glob('*.png')))
