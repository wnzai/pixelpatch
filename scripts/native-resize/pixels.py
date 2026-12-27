"""Read non-interlaced 8-bit RGB/RGBA PNG independently. Compare pixel data, not compressed streams."""
import struct,zlib,sys,hashlib,json,math
from collections import Counter
from pathlib import Path
def paeth(a,b,c):
 q=a+b-c
 return min((a,b,c),key=lambda x:abs(q-x))
def png(path):
 raw=Path(path).read_bytes()
 assert raw[:8]==b'\x89PNG\r\n\x1a\n'
 idx=8
 parts=[]
 while idx<len(raw):
  n,kind=struct.unpack_from('>I4s',raw,idx)
  chunk=raw[idx+8:idx+8+n]
  assert zlib.crc32(kind+chunk)==struct.unpack_from('>I',raw,idx+8+n)[0]
  idx+=12+n
  if kind==b'IHDR':
   w,h,depth,ct,comp,filt,interlace=struct.unpack('>IIBBBBB',chunk)
   assert (depth,comp,filt,interlace)==(8,0,0,0) and ct in [2,6]
   bpp={2:3,6:4}[ct]
  if kind==b'IDAT':parts.append(chunk)
  if kind==b'IEND':break
 assert idx==len(raw) and kind==b'IEND'
 data=zlib.decompress(b''.join(parts))
 stride=w*bpp
 assert len(data)==h*(stride+1)
 prev=bytes(stride)
 rows=[]
 for y in range(h):
  pos=y*(stride+1)
  mode=data[pos]
  row=bytearray(data[pos+1:pos+1+stride])
  assert mode in range(5)
  if mode:
   for i in range(stride):
    a=row[i-bpp] if i>=bpp else 0
    b=prev[i]
    c=prev[i-bpp] if i>=bpp else 0
    pred=(a,b,(a+b)//2,paeth(a,b,c))[mode-1]
    row[i]=(row[i]+pred)&255
  prev=row
  if bpp==3:rows.append([tuple(row[i:i+3])+(255,) for i in range(0,stride,3)])
  else:rows.append([tuple(row[i:i+4]) for i in range(0,stride,4)])
 return rows
def weights(size,target):
 # Independent double precision Catmull-Rom interpolation for the small upscaled inputs.
 def kernel(x):
  x=abs(x)
  if x<1:return 1-2.5*x*x+1.5*x*x*x
  if x<2:return 2-4*x+2.5*x*x-0.5*x*x*x
  return 0.
 for i in range(target):
  x=(i+.5)*size/target-.5
  idx=range(max(0,math.floor(x)-1),min(size,math.floor(x)+3))
  vals=[kernel(j-x) for j in idx]
  yield [(j,v/sum(vals)) for j,v in zip(idx,vals)]
def reference(src,w,h):
 xweights=list(weights(len(src[0]),w))
 vertical=[]
 for wy in weights(len(src),h):
  vertical.append([tuple(sum(src[j][x][c]*v for j,v in wy) for c in range(4)) for x in range(len(src[0]))])
 def conv(row,wx):
  return tuple(min(255,max(0,math.floor(sum(row[i][c]*v for i,v in wx)+.5))) for c in range(4))
 return [[conv(row,wx) for wx in xweights] for row in vertical]
def stats(a,b):
 assert len(a)==len(b) and len(a[0])==len(b[0])
 hist=[Counter() for _ in range(4)]
 points=[]
 for y,(row,other) in enumerate(zip(a,b)):
  for x,(p,q) in enumerate(zip(row,other)):
   diff=[abs(u-v) for u,v in zip(p,q)]
   for c,d in enumerate(diff):hist[c][d]+=1
   if any(diff):points.append((x,y))
 return dict(pixels=len(a)*len(a[0]),changed=len(points),max=[max(h) for h in hist],hist=[dict(sorted(h.items())) for h in hist],bbox=[min(x for x,y in points),min(y for x,y in points),max(x for x,y in points),max(y for x,y in points)] if points else None)
def check(path,root,mode):
 rows=png(path)
 n,tile=(2,260) if mode=='single' else (3,240)
 assert (len(rows[0]),len(rows))==(n*(tile+16)+16,tile+32)
 sources=['a.png','b.png','sub/c.png'][:n]
 rectangles=[]
 for i,name in enumerate(sources):
  src=png(root/('real' if mode=='single' else 'out-real')/name)
  maxsize=tile-2*(tile//18)
  scale=maxsize/max(len(src),len(src[0]))
  w,h=[math.floor(n*scale+.5) for n in [len(src[0]),len(src)]]
  left=16+i*(tile+16)
  x,y=left+(tile-w)//2,16+(tile-h)//2
  thumb=[r[x:x+w] for r in rows[y:y+h]]
  result=stats(thumb,reference(src,w,h))
  print(path,name,'box',x,y,w,h,'ref',json.dumps(result),flush=True)
  assert max(result['max'])<=1
  rectangles.append((x,y,w,h))
 for y,row in enumerate(rows):
  for x,v in enumerate(row):
   col=(x-16)//(tile+16)
   dx=(x-16)%(tile+16)
   dy=y-16
   if col<0 or col>=n or dx>=tile or dy<0 or dy>=tile:expected=(248,250,252,255)
   elif dx in [0,tile-1] or dy in [0,tile-1]:expected=(229,231,235,255)
   else:
    l,t,w,h=rectangles[col]
    if l<=x<l+w and t<=y<t+h:continue
    expected=(255,255,255,255)
   assert v==expected,(x,y,v,expected)
 print(path,'geometry PASS',hashlib.sha256(Path(path).read_bytes()).hexdigest())
 return rows,rectangles
def compare(a,b,mode,reference_root=None):
 f='real.png' if mode=='single' else 'real-batch.png'
 rows,rects=check(a/f,a,mode)
 other,rects2=check(b/f,reference_root or b,mode)
 assert rects==rects2
 print('compare',mode,json.dumps(stats(rows,other)))
 for i,(x,y,w,h) in enumerate(rects):
  crop=lambda r:[line[x:x+w] for line in r[y:y+h]]
  print('tile',i+1,json.dumps(stats(crop(rows),crop(other))))
if __name__=='__main__':
 a,b=map(Path,sys.argv[1:3])
 for mode in ['single','batch']:compare(a,b,mode,a if '--use-first-inputs' in sys.argv else None)
