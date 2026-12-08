"""Draws profile.png (the cradle rocked each way) from parts.py. Needs manifold3d, numpy, pillow."""
import sys, math
sys.path.insert(0, str(__import__('pathlib').Path(__file__).parent))
import parts
from PIL import Image, ImageDraw, ImageFont
S=2.6
W,H=1500,560
img=Image.new('RGB',(W,H),'white'); d=ImageDraw.Draw(img)
try: F=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',18)
except: F=None
br=parts.bracket(); bb=br.bounding_box(); prof=br.slice((bb[2]+bb[5])/2).to_polygons()
t=math.radians(30)
def tr(p,rot,ox,oy):
    c,s=math.cos(rot),math.sin(rot); x,y=p
    return (x*c-y*s, x*s+y*c)
def scene(rot, cx, title):
    pts=[[tr(p,rot,0,0) for p in poly] for poly in prof]
    miny=min(y for poly in pts for x,y in poly)
    def scr(x,y): return (cx+S*x, 470-S*(y-miny))
    for poly in pts: d.polygon([scr(*p) for p in poly], outline='black', fill=(220,220,225))
    # boards and pages (page half-width 170 mm drawn shortened to 150)
    for u in (parts.np.array([-math.cos(t),math.sin(t)]), parts.np.array([math.cos(t),math.sin(t)])):
        up=parts.np.array([-u[1],u[0]]) if u[0]>0 else parts.np.array([u[1],-u[0]])
        a=u*parts.SPINE; b=u*150
        q=[a,b,b+up*parts.BOARD,a+up*parts.BOARD]
        d.polygon([scr(*tr(p,rot,0,0)) for p in q], outline=(120,80,30), fill=(205,170,120))
        pa=a+up*(parts.BOARD+1); pb=u*140+up*(parts.BOARD+1)
        d.line([scr(*tr(pa,rot,0,0)),scr(*tr(pb,rot,0,0))], fill=(40,90,200), width=4)
    d.line((cx-S*210,470,cx+S*210,470),fill='gray',width=2)
    d.text((max(10,cx-S*130),20),title,fill='black',font=F)
    # camera arrow
    d.line((cx-S*60,60,cx-S*60,110) if rot>0 else (cx+S*60,60,cx+S*60,110),fill=(200,60,60),width=3)
scene(t, 420, 'Rocked left: the left page lies level (blue = pages)')
scene(-t, 1080, 'Rocked right: the right page lies level')
d.text((20,520),'Red: the camera, straight down. The level page is kept (Facing page); the other is left out.',fill=(200,60,60),font=F)
img.save(str(__import__('pathlib').Path(__file__).parent / 'profile.png'))
