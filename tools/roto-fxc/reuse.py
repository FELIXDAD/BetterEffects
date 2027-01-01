"""Share matrix and softmax pipelines by passing the actual shape as a uniform."""
from pathlib import Path
import struct,hashlib,re
def bind(src):
    n=src.count("@binding(")
    src=re.sub(r"array<V,\d+>","array<V>",src)
    return src.replace("@compute",f"@group(0) @binding({n}) var<uniform> dims:vec4u;\n@compute",1)
def matrix(src):
    m,n=map(int,re.search(r"if r>=(\d+)u \|\| c>=(\d+)u",src).groups())
    k=int(re.search(r"for\(var t=0u;t<(\d+)u;",src)[1])
    stride=int(re.search(r"let ib=id.z\*(\d+)u",src)[1])
    assert stride==k*4*n and m%2==0
    expr=re.search(r"dst\[iy\+0u\]=V\((.*)\);",src)[1]
    scale=1.
    if expr=="s00" or expr.startswith("s00*"):
        if expr!="s00":scale=float(expr[4:])
        expr="s00*bitcast<f32>(dims.w)"
    g=bind(src.split("let r=id.y")[0])+"""
let r=id.y*2u;let c=id.x;
if r>=dims.x || c>=dims.y{return;}
let k=dims.z;let n=dims.y;
let ia=(id.z*dims.x+r)*k;let ib=id.z*(4u*k*n)+c;let iy=(id.z*dims.x+r)*n+c;
var s00=vec4f(0.0);
var s10=vec4f(0.0);
for(var t=0u;t<k;t++){
  let a0=src[ia+t];let a1=src[ia+k+t];
"""
    for j,ch in enumerate("xyzw"):
        g+=f"  let b{j}=w[ib+(t*4u+{j}u)*n];\n"
        for a in range(2):
            g+=f"  s{a}0=fma(vec4f(a{a}.{ch}),b{j},s{a}0);\n"
    g+="}\n"
    g+="dst[iy] = V("+expr+");\n"
    g+="dst[iy+n] = V("+expr.replace('s00','s10').replace('iy+0u','iy+n')+");\n}\n"
    return g,struct.pack('<IIIf',m,n,k,scale),[(n+7)//8,(m+15)//16]
def softmax(src):
    n=int(re.search(r"let row=wg.x\*(\d+)u",src)[1])
    g=bind(src).replace(f"let row=wg.x*{n}u;","let row=wg.x*dims.x;").replace(f"i<{n}u;i+=", "i<dims.x;i+=")
    assert g.count("i<dims.x;")==3
    return g,struct.pack("<4I",n,0,0,0),[]
def generate():
    lines=Path('graph').read_text().splitlines()
    out=Path('shared')
    out.mkdir(exist_ok=True)
    by_name={}
    blob=bytearray()
    headers=[]
    for i,line in enumerate(lines):
        if not line.startswith("op "): continue
        a=line.split()
        name=a[1]
        if name not in by_name:
            src=Path(name).read_text()
            if "var s00=" in src:g,r,tile=matrix(src)
            elif "var high=vec4f" in src:g,r,tile=softmax(src)
            else:continue
            u='uniform.'+str(len(headers))
            ident=hashlib.sha256(g.encode()).hexdigest()[:16]
            path=(out/(ident+'.wgsl')).as_posix()
            Path(path).write_text(g)
            headers.append(f"data {u} 16 dims {len(blob)} copy")
            blob+=r
            by_name[name]=(u,path,tile)
        u,a[1],tile=by_name[name]
        if tile:a[2:4]=map(str,tile)
        lines[i]=' '.join(a+[u])
    assert len(headers)==85
    Path('dims').write_bytes(blob)
    lines[1:1]=headers
    Path('graph').write_text('\n'.join(lines)+'\n')
    print("Pipelines",len(set(l.split()[1] for l in lines if l.startswith('op '))))
if __name__=="__main__":generate()
