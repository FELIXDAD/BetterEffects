from pathlib import Path
from struct import pack
W,H=256,128
def b(fmt,*v):return pack('>'+fmt,*v)
def n(v):return b('I',v)
def blob(data):return n(len(data))+data
def block(tag,data):return b'8BIM'+tag+blob(data+bytes(-len(data)%4))
def text(s):return n(len(s)+1)+s.encode('utf-16be')+b'\0\0'
def key(s):return n(0 if len(s)==4 else len(s))+s.encode('ascii')
def desc(kind,items):return text('')+key(kind)+n(len(items))+b''.join(key(k)+v for k,v in items.items())
def inner(kind,items):return b'Objc'+desc(kind,items)
def doub(x):return b'doub'+b('d',x)
def one(x):return b'long'+b('i',x)
def enum(k,v):return b'enum'+key(k)+key(v)
def unit(k,x):return b'UntF'+k.encode()+b('d',x)
def seq(*v):return b'VlLs'+n(len(v))+b''.join(v)
def rgb(c):return inner('RGBC',dict(zip(['Rd  ','Grn ','Bl  '],map(doub,c))))
def layer(name,ind,extra=b'',planes=None,vis=False):
 w,h=(W,H) if planes else (0,0)
 channels=planes or [b'']*4
 streams=[b'\0\0'+p for p in channels]
 rec=b('4iH',0,0,h,w,4)+b''.join(b('hI',i,len(s)) for i,s in zip([-1,0,1,2],streams))
 raw=bytes([len(name)])+name.encode('ascii')
 opts=n(0)*2+raw+bytes(-len(raw)%4)+block(b'lyid',n(ind))+extra
 rec+=b'8BIMnorm'+bytes([255,0,(0 if vis else 2)+(0 if planes else 24),0])+blob(opts)
 return rec,b''.join(streams)
def rect(name,ind,extra):
 global W,H
 W,H=48,32
 rec,stream=layer(name,ind,extra,[bytes([v])*W*H for v in [255,238,75,127]],True)
 W,H=256,128
 return b('4i',48,104,80,152)+rec[16:],stream
knots=[
 ((72,40),(72,40),(104,8)),
 ((152,8),(184,40),(184,40)),
 ((184,88),(184,88),(152,104)),
 ((104,104),(72,88),(72,88)),
]
def point(x,y):
 return b('ii',int(y/H*2**24),int(x/W*2**24))
def color_stop(pos,c):
 return inner('Clrt',{'Clr ':rgb(c),'Type':enum('Clry','UsrS'),'Lctn':one(pos),'Mdpn':one(50)})
def alpha_stop(pos):
 return inner('TrnS',{'Opct':unit('#Prc',100),'Lctn':one(pos),'Mdpn':one(50)})
gradient=inner('Grdn',{'Nm  ':b'TEXT'+text('Two colors'),'GrdF':enum('GrdF','CstS'),'Intr':doub(4096),'Clrs':seq(color_stop(0,[10,20,90]),color_stop(4096,[255,210,90])),'Trns':seq(alpha_stop(0),alpha_stop(4096))})
fill=block(b'GdFl',n(16)+desc('null',{'Angl':unit('#Ang',90),'Type':enum('GrdT','Lnr '),'Scl ':unit('#Prc',100),'Grad':gradient}))
for name, path in [('Gradient',[(104,48),(152,48),(152,80),(104,80)]),('Shift',[(96,16),(176,16),(176,96),(96,96)]),('Curve',None)]:
 mask=b('II',3,0)+b('H24x',6)+b('HHH20x',0,4,1)
 if path:
  mask+=b''.join(b('H',1)+point(x,y)*3 for x,y in path)
 else:
  mask+=b''.join(b('H',2)+b''.join(point(x,y) for x,y in knot) for knot in knots)
 layers=[layer('Background',11,planes=[bytes([v])*W*H for v in (255,0,0,0)],vis=True),rect('Pixels',12,b''),rect('Vector',13,fill+block(b'vmsk',mask)),rect('PlainFill',14,fill),rect('LiveVector',15,fill+block(b'vsms',mask))]
 info=b('h',len(layers))+b''.join(r for r,p in layers)+b''.join(p for r,p in layers)
 section=blob(info+bytes(-len(info)%2))+n(0)
 file=Path(name+'.psd')
 file.write_bytes(b'8BPS'+b('H6xHIIHH',1,3,H,W,8,3)+n(0)*2+blob(section)+b'\0\0'+b''.join(bytes(v if 104<=x<152 and 48<=y<80 else 0 for y in range(H) for x in range(W)) for v in (238,75,127)))
