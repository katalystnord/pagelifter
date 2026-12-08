# Prototype (2026-12-04): find the PageLifter calibration sheet in a capture,
# number its dots, fit a homography (and optionally radial distortion), and
# print the local scale across the sheet. Usage: python3 proto_dots.py CAPTURE.jpg
import sys, numpy as np
from PIL import Image
from scipy import ndimage, optimize
img=np.asarray(Image.open(sys.argv[1]).convert('L')).astype(np.float32)
H,W=img.shape
# sheet: bright region; local threshold for dots: dark blobs on bright paper
bg=ndimage.uniform_filter(img,151)
paper=bg>120
dark=(img<0.55*bg)&paper
lab,n=ndimage.label(dark)
idx=np.arange(1,n+1)
area=ndimage.sum(dark,lab,idx)
com=np.array(ndimage.center_of_mass(img.max()-img,lab,idx))  # intensity-weighted
sl=ndimage.find_objects(lab)
asp=np.array([ (s[0].stop-s[0].start)/(s[1].stop-s[1].start) for s in sl])
ok=(area>300)&(area<20000)&(asp>0.7)&(asp<1.4)
fill=np.array([area[i]/((sl[i][0].stop-sl[i][0].start)*(sl[i][1].stop-sl[i][1].start)) for i in range(n)])
ok&=fill>0.6
A=area[ok]; P=com[ok][:,::-1]  # x,y
med=np.median(A)
dots=P[(A>0.5*med)&(A<2*med)]; marks=P[A>2.8*med]
print('dots',len(dots),'markers',len(marks),'median area',med)
assert len(marks)==3
# identify markers: corner one is the one whose distances to the other two are 20mm and 10mm
d=lambda a,b: np.hypot(*(a-b))
best=None
for i in range(3):
    o=[j for j in range(3) if j!=i]
    da,db=d(marks[i],marks[o[0]]),d(marks[i],marks[o[1]])
    if da<db: o=o[::-1]; da,db=db,da  # o[0]: far (along cols, +2), o[1]: near (+1 row)
    score=abs(da/db-2)
    if best is None or score<best[0]: best=(score,i,o)
_,i,o=best
m11,m31,m12=marks[i],marks[o[0]],marks[o[1]]
# initial affine: grid (c,r) -> image
ex=(m31-m11)/2; ey=(m12-m11)
org=m11-ex-ey
print('pitch px ~',np.hypot(*ex),np.hypot(*ey))
pts=np.vstack([dots,marks])
# assign grid coords iteratively with homography
def fit_h(g,p):
    A=[]
    for (u,v),(x,y) in zip(g,p):
        A.append([u,v,1,0,0,0,-x*u,-x*v,-x]); A.append([0,0,0,u,v,1,-y*u,-y*v,-y])
    _,_,Vt=np.linalg.svd(np.array(A)); return Vt[-1].reshape(3,3)
def apply(Hm,g):
    q=np.c_[g,np.ones(len(g))]@Hm.T; return q[:,:2]/q[:,2:]
M=np.array([[ex[0],ey[0],org[0]],[ex[1],ey[1],org[1]],[0,0,1]])
for it in range(6):
    inv=np.linalg.inv(M)
    g=apply(inv,pts); gr=np.round(g)
    good=(np.abs(g-gr).max(1)<0.25)&(gr[:,0]>=0)&(gr[:,0]<19)&(gr[:,1]>=0)&(gr[:,1]<24)
    M=fit_h(gr[good],pts[good]); M/=M[2,2]
print('assigned',good.sum(),'of',len(pts),'expected 456')
G=gr[good]*10.0+np.array([15,30]); X=pts[good]   # mm on sheet
Hm=fit_h(G,X)
r=apply(Hm,G)-X
print('homography only: rms %.2f px, max %.2f px'%(np.sqrt((r**2).sum(1).mean()),np.hypot(*r.T).max()))
# homography + radial distortion (k1,k2) about centre c, in normalized coords
f=4700.0
def model(p):
    h=np.r_[p[:8],1].reshape(3,3); k1,k2,cx,cy=p[8:12]
    u=apply(h,G)   # undistorted image coords
    c=np.array([W/2+cx,H/2+cy]); q=(u-c)/f; r2=(q**2).sum(1)
    return c+q*(1+k1*r2+k2*r2*r2)[:,None]*f
H0=Hm/Hm[2,2]
p0=np.r_[H0.ravel()[:8],0,0,0,0]
res=optimize.least_squares(lambda p:(model(p)-X).ravel(),p0,x_scale='jac')
rr=model(res.x)-X
print('with lens k1 %.4f k2 %.4f centre offset %.0f,%.0f: rms %.2f px, max %.2f'%(*res.x[8:12],np.sqrt((rr**2).sum(1).mean()),np.hypot(*rr.T).max()))
# scale and tilt from homography: local scale (px per mm) at several places
for (u,v,name) in [(15,30,'top-left'),(195,30,'top-right'),(15,260,'bottom-left'),(195,260,'bottom-right'),(105,145,'centre')]:
    a=apply(Hm,np.array([[u,v],[u+1,v],[u,v+1]]))
    print(f'{name:12s} px/mm x {np.hypot(*(a[1]-a[0])):.3f} y {np.hypot(*(a[2]-a[0])):.3f}  at {a[0].round()}')
