#!/usr/bin/env python3
"""Build the original, portable Signal Station sample. Standard library only.

Bakes the station's machined hardware, ceramic reflector and concrete platform
into material-grouped glTF meshes. No downloaded models or textures; generated
color maps and markings are original. The outer Aurora scene stays editable
and includes a reusable Relay prefab. Regenerate with python3 <this file>.
"""
import base64, json, math, random, struct, zlib
from pathlib import Path

TAU=math.tau
def mix(a,b,t): return tuple(x+(y-x)*t for x,y in zip(a,b))
def add(a,b): return tuple(x+y for x,y in zip(a,b))
def sub(a,b): return tuple(x-y for x,y in zip(a,b))
def mul(a,s): return tuple(x*s for x in a)
def cross(a,b): return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def norm(a): return mul(a,1/max(math.sqrt(sum(x*x for x in a)),1e-9))
def srgb(v): return v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4

def png(w,h,rows):
    def chunk(name,data): return struct.pack('>I',len(data))+name+data+struct.pack('>I',zlib.crc32(name+data)&0xffffffff)
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>2I5B',w,h,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b''.join(b'\0'+r for r in rows),9))+chunk(b'IEND',b'')

def surface(rgb, seed, strength, brush=False):
    rng=random.Random(seed); n=96
    rows=[]; stains=[(rng.random()*n,rng.random()*n,rng.uniform(7,23),rng.uniform(-1,1)) for _ in range(9)]
    grooves=[rng.uniform(-.4,.4) for _ in range(n)]
    for y in range(n):
        row=bytearray()
        for x in range(n):
            tone=rng.gauss(0,.19)+.22*math.sin(x*.12+y*.08)
            for cx,cy,r,w in stains: tone+=.24*w*max(0,1-math.hypot(x-cx,y-cy)/r)
            if brush: tone=grooves[y]+tone*.36+.10*math.sin(x*.5+y*.02)
            row.extend(max(0,min(255,round(c+strength*tone))) for c in rgb)
        rows.append(bytes(row))
    return png(n,n,rows)

MATS={
 'frame':((72,76,78),.12,.72,0,surface((72,76,78),17,13)),
 'steel':((122,128,130),.55,.52,0,surface((122,128,130),19,12,True)),
 'ceramic':((201,198,186),.12,.52,0,surface((201,198,186),23,12)),
 'rim':((149,155,151),.42,.40,0,None),
 'rubber':((32,35,37),.03,.92,0,None),
 'concrete':((125,126,120),.0,.88,0,surface((125,126,120),12,14)),
 'edge':((67,71,71),.07,.79,0,surface((67,71,71),39,22)),
 'paint':((191,151,88),.14,.64,0,None),
 'copper':((155,111,68),.55,.43,0,None),
 'instrument':((53,76,75),.25,.39,0,None),
 'status':((232,163,78),.12,.38,.68,None),
 'pilot':((159,198,188),.12,.42,.26,None),
 'shadow':((19,21,22),.0,.98,0,None),
}
def sign_png(lines, w=96,h=48):
    glyphs={
     '0':["01110","11011","11011","11011","01110"], '7':["11111","00011","00110","01100","11000"],
     'A':["01110","11011","11111","11011","11011"], 'U':["11011","11011","11011","11011","01110"],
     'R':["11110","11011","11110","11011","11011"], 'O':["01110","11011","11011","11011","01110"],
     'F':["11111","11000","11110","11000","11000"], 'I':["11111","00100","00100","00100","11111"],
     'E':["11111","11000","11110","11000","11111"], 'L':["11000","11000","11000","11000","11111"],
     'D':["11110","11011","11011","11011","11110"], 'S':["01111","11000","01110","00011","11110"],
     'T':["11111","00100","00100","00100","00100"], 'N':["10001","11001","10101","10011","10001"],
     'X':["11011","01010","00100","01010","11011"], ' ':["00000"]*5,
     '/':["00001","00010","00100","01000","10000"],
     'C':["01111","11000","11000","11000","01111"],
     'V':["11011","11011","11011","01010","00100"],
     '1':["00100","01100","00100","00100","01110"],
    }
    pixels=[bytearray(bytes((42,46,49))*w) for _ in range(h)]
    def fill(x,y,ww,hh,c):
      for j in range(max(y,0),min(y+hh,h)):
       for i in range(max(x,0),min(x+ww,w)):pixels[j][i*3:i*3+3]=bytes(c)
    fill(0,0,2,h,(166,134,85))
    for text,y,scale,col in lines:
      x=9
      for char in text:
       for j,row in enumerate(glyphs[char]):
        for i,a in enumerate(row):
          if a=='1':fill(x+i*scale,y+j*scale,scale,scale,col)
       x+=6*scale
    return png(w,h,[bytes(p) for p in pixels])
MATS['idplate']=((255,255,255),.05,.86,0,sign_png([('07',5,5,(219,211,188)),('RX / FIELD',36,1,(173,176,170))]))
MATS['controlplate']=((255,255,255),.06,.82,0,sign_png([('AURORA',6,2,(208,208,194)),('FIELD STATION',25,1,(176,179,171)),('RX  07',36,1,(192,151,88))]))

class Model:
    def __init__(self):self.groups={}
    def v(self,m,ps,ns,uvs,inds):
        g=self.groups.setdefault(m,[[],[],[],[]]);k=len(g[0]);g[0].extend(ps);g[1].extend(ns);g[2].extend(uvs);g[3].extend(i+k for i in inds)
    def quad(self,m,ps,normal=None,uvs=((0,1),(1,1),(1,0),(0,0))):
        ns=[normal or norm(cross(sub(ps[1],ps[0]),sub(ps[2],ps[0])))]*4
        self.v(m,ps,ns,uvs,(0,1,2,0,2,3))
    def tri(self,m,ps):
        ns=[norm(cross(sub(ps[1],ps[0]),sub(ps[2],ps[0])))]*3
        self.v(m,ps,ns,((0,0),(1,0),(.5,1)),[0,1,2])
    def box(self,m,c,size,bevel=0):
        x,y,z=mul(size,.5); dx,dy,dz=c
        # Chamfer corners and bevel horizontal edges, where the key light catches them.
        b=min(bevel,x*.45,y*.45,z*.45)
        def polygon(x,z,y,q):
            q=min(q,x*.5,z*.5)
            pts=[(x-q,z),(x,z-q),(x,-z+q),(x-q,-z),(-x+q,-z),(-x,-z+q),(-x,z-q),(-x+q,z)]
            return [(dx+a,dy+y,dz+d) for a,d in pts]
        if b==0:
            rings=[polygon(x,z,-y,0),polygon(x,z,y,0)]
            # use ordinary quad cube (do not generate zero-area corner faces)
            rings=[[arr[i] for i in (0,2,4,6)] for arr in rings]
        else:
            rings=[polygon(x-b,z-b,-y,b*.35),polygon(x,z,-y+b,b),
                   polygon(x,z,y-b,b),polygon(x-b,z-b,y,b*.35)]
        for lo,hi in zip(rings,rings[1:]):
            for i in range(len(lo)):
                j=(i+1)%len(lo)
                self.quad(m,[lo[i],lo[j],hi[j],hi[i]])
        for ring,reverse in [(rings[0],True),(rings[-1],False)]:
            # ring order gives upward normals.
            for i in range(1,len(ring)-1):
                pts=[ring[0],ring[i],ring[i+1]]
                if reverse:pts.reverse()
                self.v(m,pts,[(0,-1 if reverse else 1,0)]*3,[((v[0]-dx)/(2*x)+.5,(v[2]-dz)/(2*z)+.5) for v in pts],[0,1,2])
    def cylinder(self,m,a,b,r,n=16,r2=None,caps=True):
        axis=norm(sub(b,a)); h=norm(cross(axis,(0,0,1) if abs(axis[2])<.9 else (1,0,0))); v=cross(axis,h)
        if r2 is None:r2=r
        ring=[add(mul(h,math.cos(i*TAU/n)),mul(v,math.sin(i*TAU/n))) for i in range(n)]
        for i in range(n):
            j=(i+1)%n
            p,q=add(a,mul(ring[i],r)),add(a,mul(ring[j],r))
            u,w=add(b,mul(ring[i],r2)),add(b,mul(ring[j],r2))
            self.v(m,[p,q,w,u],[ring[i],ring[j],ring[j],ring[i]],[(i/n,1),((i+1)/n,1),((i+1)/n,0),(i/n,0)],[0,1,2,0,2,3])
            if caps:
                self.tri(m,[a,q,p]);self.tri(m,[b,u,w])
    def vertical(self,m,x,z,lo,hi,r,n=24,r2=None):self.cylinder(m,(x,lo,z),(x,hi,z),r,n,r2)
    def pipe(self,m,points,r,n=8):
        for a,b in zip(points,points[1:]):self.cylinder(m,a,b,r,n,caps=False)
    def torus(self,m,r,small,z,n=64,sides=6):
        def point(i,j):
            theta=i*TAU/n;phi=j*TAU/sides
            radial=(math.cos(theta), math.sin(theta),0)
            pos=add(mul(radial,r+small*math.cos(phi)),(0,0,z+small*math.sin(phi)))
            normal=add(mul(radial,math.cos(phi)),(0,0,math.sin(phi)))
            return pos,normal
        for i in range(n):
            for j in range(sides):
                values=[point(i,j),point(i+1,j),point(i+1,j+1),point(i,j+1)]
                self.v(m,[p for p,_ in values],[v for _,v in values],[(i/n,j/sides),((i+1)/n,j/sides),((i+1)/n,(j+1)/sides),(i/n,(j+1)/sides)],[0,1,2,0,2,3])
    def decal(self,m,x0,x1,y0,y1,z):
        self.quad(m,[(x0,y0,z),(x1,y0,z),(x1,y1,z),(x0,y1,z)],(0,0,1))
    def glb(self):
        blob=bytearray(); views=[]; acc=[]; meshes=[]; materials=[]; images=[]; textures=[]
        def view(data,target=None):
            blob.extend(b'\0'*(-len(blob)%4)); offset=len(blob);blob.extend(data)
            v={'buffer':0,'byteOffset':offset,'byteLength':len(data)}
            if target:v['target']=target
            views.append(v);return len(views)-1
        def accessor(data,kind,ct,n,target,limits=None):
            idx=view(data,target);ac={'bufferView':idx,'componentType':ct,'count':n,'type':kind}
            if limits:ac.update(min=limits[0],max=limits[1])
            acc.append(ac);return len(acc)-1
        for material,g in self.groups.items():
            rgb,metal,rough,em,tex=MATS[material]
            p,n,uv,indices=g
            pack=lambda items,fmt:b''.join(struct.pack(fmt,*a) for a in items)
            pos=accessor(pack(p,'<3f'),'VEC3',5126,len(p),34962,([min(v[i] for v in p) for i in range(3)],[max(v[i] for v in p) for i in range(3)]))
            normal=accessor(pack(n,'<3f'),'VEC3',5126,len(n),34962)
            coords=accessor(pack(uv,'<2f'),'VEC2',5126,len(uv),34962)
            ind=accessor(struct.pack('<'+'H'*len(indices),*indices),'SCALAR',5123,len(indices),34963)
            col=[srgb(v/255.) for v in rgb]
            pm={'baseColorFactor':[*(col if not tex else [1,1,1]),1],'metallicFactor':metal,'roughnessFactor':rough}
            if tex:
                images.append({'bufferView':view(tex),'mimeType':'image/png'})
                textures.append({'source':len(images)-1})
                pm['baseColorTexture']={'index':len(textures)-1}
            materials.append({'name':material,'pbrMetallicRoughness':pm,'emissiveFactor':[min(1,v*em) for v in col]})
            meshes.append({'attributes':{'POSITION':pos,'NORMAL':normal,'TEXCOORD_0':coords},'indices':ind,'material':len(materials)-1})
        doc={'asset':{'version':'2.0','generator':'Aurora Original Signal Station Workshop'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0}],'meshes':[{'primitives':meshes}],'accessors':acc,'bufferViews':views,'buffers':[{'byteLength':len(blob)}],'materials':materials}
        if images:doc.update(images=images,textures=textures)
        data=json.dumps(doc,separators=(',',':')).encode();data+=b' '*(-len(data)%4);blob.extend(b'\0'*(-len(blob)%4))
        return struct.pack('<4sII',b'glTF',2,28+len(data)+len(blob))+struct.pack('<I4s',len(data),b'JSON')+data+struct.pack('<I4s',len(blob),b'BIN\0')+blob

def platform():
    m=Model()
    m.box('edge',(0,-.24,0),(7.9,.34,5.75),.085)
    m.box('concrete',(0,-.035,0),(7.84,.14,5.69),.045)
    # Perimeter drip ledge and clearly layered concrete joints.
    for x in [-3.75,3.75]:
        m.box('steel',(x,.052,0),(.09,.032,5.30),.012)
        for z in [-2.22,2.2]:
            m.box('paint',(x,.078,z),(.105,.025,.42),.01)
    for z in [-2.59,2.59]:
        m.box('steel',(0,.055,z),(7.38,.035,.09),.012)
    # Concrete expansion joints, narrow hatch trench and bolted grate.
    for z in [-1.32,1.48]:
        m.box('edge',(0,.040,z),(7.45,.015,.019))
    for x in [-2.2,2.18]:
        m.box('edge',(x,.040,0),(.021,.015,5.08))
    m.box('shadow',(2.17,.06,.16),(2.37,.05,.39),.012)
    for i in range(24):
        m.box('steel',(1.05+i*.097,.10,.16),(.065,.045,.34),.008)
    for x in [-3.61,3.61]:
      for z in [-2.43,2.43]:
       m.vertical('frame',x,z,.038,.115,.105,12)
       m.vertical('steel',x,z,.108,.147,.040,6)
    # Broad industrial floor steps and treads along the visible near edge.
    for i,(z,h) in enumerate([(2.95,-.26),(3.15,-.36)]):
        m.box('edge',(-1.82,h,z),(1.8,.15,.24),.026)
        m.box('steel',(-1.82,h+.087,z),(1.76,.025,.22),.008)
        m.box('paint',(-1.82,h+.102,z+.078),(1.66,.012,.026))
    return m

def relay():
    m=Model()
    profiles=[(-.30,-.18,1.16,1.16,'frame'),(-.18,-.10,1.21,1.14,'steel'),(-.10,.08,1.12,1.1,'frame'),(.08,.15,1.09,.97,'rim'),
              (.15,.36,.89,.84,'frame'),(.36,.40,.88,.88,'steel'),(.40,1.45,.63,.58,'ceramic'),(1.45,1.52,.64,.64,'steel'),
              (1.52,1.60,.65,.59,'frame'),(1.60,2.12,.47,.53,'frame'),(2.12,2.19,.66,.62,'rim')]
    for lo,hi,r0,r1,mat in profiles:m.vertical(mat,0,0,lo,hi,r0,32,r1)
    for i in range(10):
        theta=i*TAU/10
        x,z=math.cos(theta),math.sin(theta)
        m.vertical('steel',x*1.02,z*1.02,-.115,-.054,.065,6)
        m.vertical('frame',x*.83,z*.83,.30,.36,.046,6)
        if i%2==0:
            a=(.99*x,.16,.99*z);b=(.63*x,.65,.63*z)
            m.cylinder('frame',a,b,.061,6)
    for i in range(5):
        # Rear cooling channel ribs along the base housing.
        m.box('frame',(0,.58+i*.135,-.57),(.60,.065,.095),.017)
    m.box('frame',(0,.85,.59),(.66,.65,.145),.055)
    m.decal('idplate',-.288,.288,.58,1.12,.666)
    for x in [-.29,.29]:
        for y in [.64,1.08]:m.cylinder('steel',(x,y,.67),(x,y,.691),.021,6)
    # Two visible elbow supports for the tilting dish assembly.
    for x in [-.61,.61]:
        m.box('frame',(x,1.82,-.07),(.23,1.08,.47),.076)
        m.cylinder('steel',(x-.14,2.22,-.07),(x+.14,2.22,-.07),.27,20)
        m.cylinder('frame',(x-.16,2.22,-.07),(x+.16,2.22,-.07),.16,16)
    # Low trunk conduit ends in a weatherproof cable gland.
    m.pipe('rubber',[(.79,.23,.43),(1.00,.19,.52),(1.24,-.14,.52),(1.48,-.20,.52)],.06,10)
    m.cylinder('copper',(.78,.23,.43),(.97,.23,.43),.087,12)
    return m

def antenna():
    m=Model();R=1.63; n=64; rings=9
    # Front ceramic parabolic reflector, back bracing, rolled alloy rim.
    def zz(r):return -.33+.72*(r/R)**2
    for side,material in [(1,'ceramic'),(-1,'steel')]:
        for i in range(n):
            def pt(j,k):
                r=max(.001,R*k/rings);t=j*TAU/n
                c,s=math.cos(t),math.sin(t); z=zz(r)-(0 if side>0 else .075)
                return (r*c,r*s,z),mul(norm((-1.44*r*c/R**2,-1.44*r*s/R**2,1)),side)
            for k in range(rings):
                vals=[pt(i,k),pt(i,k+1),pt(i+1,k+1),pt(i+1,k)]
                if side<0:vals.reverse()
                m.v(material,[p for p,_ in vals],[v for _,v in vals],[(p[0]/(2*R)+.5,p[1]/(2*R)+.5) for p,_ in vals],[0,1,2,0,2,3])
    m.torus('rim',R,.043,zz(R)-.022,64,6)
    m.torus('frame',R-.12,.025,zz(R-.12)-.095,48,5)
    # Twelve fine radial sector seams and back reinforcement braces.
    for i in range(12):
        t=i*TAU/12;dx,dy=math.cos(t),math.sin(t)
        m.pipe('rim',[(r*dx,r*dy,zz(r)+.006) for r in [.28,.5,.75,1.,1.25,1.51]],.009,4)
        m.pipe('frame',[(r*dx,r*dy,zz(r)-.095) for r in [.30,.7,1.2,1.52]],.034,5)
        px,py=dx*1.53,dy*1.53
        m.cylinder('steel',(px,py,zz(1.53)+.009),(px,py,zz(1.53)+.041),.034,6)
    m.cylinder('frame',(0,0,-.99),(0,0,zz(.34)+.025),.33,24)
    m.cylinder('copper',(0,0,zz(.34)+.025),(0,0,-.22),.23,20)
    # Trussed feed horn held by three restrained dark-metal rods. No floating orb.
    for i in range(3):
        t=(i*TAU/3)+.55
        a=(1.43*math.cos(t),1.43*math.sin(t),zz(1.43)+.028)
        b=(.18*math.cos(t),.18*math.sin(t),1.10)
        m.cylinder('frame',a,b,.038,8)
        m.cylinder('rim',a,mix(a,b,.105),.052,8)
    m.cylinder('frame',(0,0,.94),(0,0,1.24),.182,20)
    m.cylinder('copper',(0,0,1.21),(0,0,1.285),.198,20)
    m.cylinder('status',(0,0,1.27),(0,0,1.285),.126,20)
    m.cylinder('frame',(0,0,1.282),(0,0,1.306),.053,12)
    return m

def cabinet():
    m=Model()
    m.box('frame',(0,.12,0),(1.46,.19,1.01),.05)
    for x in [-.56,.56]:
      for z in [-.37,.37]:m.box('frame',(x,.065,z),(.23,.13,.20),.03)
    m.box('ceramic',(0,.66,0),(1.31,1.03,.88),.07)
    m.box('frame',(0,1.193,0),(1.39,.13,.95),.047)
    m.box('frame',(0,.65,.438),(1.17,.90,.065),.028)
    m.box('steel',(0,.65,.478),(1.08,.81,.03),.013)
    m.box('frame',(0,.66,.505),(1.025,.77,.029),.022)
    m.decal('controlplate',-.455,.455,.68,1.01,.525)
    for x in [-.30,-.12,.06]:
        m.box('shadow',(x,.54,.531),(.125,.085,.022),.014)
        m.box('pilot',(x,.55,.545),(.079,.038,.013),.006)
    m.box('status',(.27,.55,.542),(.095,.055,.026),.01)
    for y in [.33,.41,.49]:
        for x in [-.39,.27]:
            m.box('shadow',(x+.12,y,.531),(.28,.030,.014),.006)
    for i in range(7):
        m.box('frame',(.657,.43+i*.093,0),(.037,.041,.55),.01)
    # Front latch and small carrying handle on the flank.
    m.box('steel',(.43,.63,.558),(.068,.21,.065),.014)
    m.cylinder('frame',(-.16,1.28,-.23),(-.16,1.48,-.23),.022,10)
    m.cylinder('pilot',(-.16,1.48,-.23),(-.16,1.55,-.23),.038,12)
    return m

def terminal():
    m=Model()
    m.box('frame',(0,.15,0),(1.24,.25,.80),.06)
    m.box('edge',(0,.41,0),(1.19,.35,.75),.055)
    m.box('steel',(0,.61,0),(1.23,.095,.79),.028)
    for x in [-.40,.40]:
        m.box('frame',(x,.35,.386),(.12,.39,.035),.018)
        m.box('paint',(x,.48,.414),(.066,.11,.018),.01)
    m.box('shadow',(0,.44,.397),(.34,.135,.018),.025)
    m.box('rim',(0,.50,.43),(.27,.034,.035),.008)
    # Recessed lid grooves/fasteners, stacked cable reel.
    for z in [-.23,.23]:m.box('frame',(0,.668,z),(1.08,.026,.025),.006)
    return m

def encode(model):return base64.b64encode(model.glb()).decode('ascii')
def entity(id,name,parent,pos=(0,0,0),rot=(0,0,0),size=(1,1,1),**components):
    return {'id':id,'name':name,'parent':parent,'transform':{'position':list(pos),'rotation':list(rot),'scale':list(size)},'components':components}
def mesh(shape,color,metal,rough,emission=0):
    return dict(shape=shape,color=color,metallic=metal,roughness=rough,emission=emission)
def make_project():
    # Fixed existing project identity, root selection and primary collection IDs.
    mats=[
      (43,'Concrete service platform',platform()),(44,'Machined relay pedestal',relay()),
      (45,'Ceramic parabolic reflector',antenna()),(46,'RX-07 control cabinet',cabinet()),
      (47,'Field service toolbox',terminal())]
    assets=[dict(id=id,name=name,data=encode(model)) for id,name,model in mats]
    entries=[
      entity(2,'Relay',None,(0,.35,0),model=44),
      entity(5,'Reflector',2,(.03,2.66,.76),(-21,3,0),model=45),
      entity(14,'Link beacon',2,(0,3.39,-.65),size=(.13,.34,.13),mesh=mesh('cylinder',[.26,.29,.30],.55,.5)),
      entity(15,'Beacon indicator',2,(0,3.55,-.65),size=(.15,.09,.15),mesh=mesh('cylinder',[.85,.65,.34],.1,.5,1.5)),
      entity(16,'Service platform',None,model=43),
      entity(17,'Field equipment',None),
      entity(18,'Control cabinet',17,(2.7,.065,-1.45),(0,-7,0),model=46),
      entity(22,'Service toolbox',17,(-2.8,.075,.94),(0,6,0),model=47),
      entity(24,'Spare junction case',17,(-2.8,.075,-.9),(0,90,0),size=(.79,.79,.79),model=47),
      entity(26,'Key Light',None,rot=(-37,13,0),light=dict(color=[1,.96,.90],intensity=4.0)),
      # XYZ Euler order matches authored camera aimed from the front-right.
      entity(27,'Camera',None,(7.25,6.5,10.55),(-27,32.5,0),camera=dict(fov=39)),
    ]
    template=[]
    # Build the reusable prefab from the exact edited relay hierarchy.
    map_id={2:28,5:31,14:40,15:41}
    for ent in entries[:4]:
      clone=json.loads(json.dumps(ent));clone['id']=map_id[ent['id']]
      clone['parent']=map_id[ent['parent']] if ent['parent'] else None
      template.append(clone)
    return dict(version=2,name='Signal Station',startup=1,next_id=48,scenes=[dict(id=1,name='Signal Station',entities=entries)],prefabs=[dict(id=42,name='Relay',entities=template)],assets=assets,ray_traced_shadows=False,spatial_antialiasing=True,render_scale=1)
if __name__=='__main__':
    project=make_project()
    output=Path(__file__).with_name('signal-station.json')
    output.write_text(json.dumps(project,indent=2)+'\n')
    print("Wrote",output.name,output.stat().st_size,"bytes")
