"""Time the D3DCompile call, apart from translation and pipeline creation."""
from pathlib import Path
import csv, re, sys
def instrument():
    path=Path("../../vendor/wgpu-hal/src/dx12/shader_compilation.rs")
    src=path.read_text()
    begin=src.index("    let hr = fxc.compile(")
    end=src.index("    match hr {",begin)
    src=src[:begin]+"    let timer = std::time::Instant::now();\n"+src[begin:end]+('    std::println!("FXC,{:.6}", timer.elapsed().as_secs_f64()*1000.);\n')+src[end:]
    path.write_text(src)
def smaller():
    graph=Path("graph").read_text()
    def short(match):
        name=match[1]
        path=Path(name)
        src=path.read_text()
        shape=re.search(r"let r=id.y\*4u;let c=id.x\*[12]u;if r>=(\d+)u \|\| c>=(\d+)u",src)
        if not shape:return match[0]
        rows,cols=map(int,shape.groups())
        def keep(line):
            return not re.search(r"\bs(?!00)\d\d\b|\blet a[123]=|\blet b\d1=",line)
        src="\n".join(line for line in src.splitlines() if keep(line))
        src=re.sub(r"let r=id.y\*4u;let c=id.x\*[12]u;","let r=id.y;let c=id.x;",src)
        newpath=Path("small")/path.name
        newpath.parent.mkdir(exist_ok=True)
        newpath.write_text(src+"\n")
        return f"op small/{path.name} {(cols+7)//8} {(rows+7)//8}"
    graph=re.sub(r"^op (\S+) \d+ \d+",short,graph,flags=re.M)
    assert "op small/" in graph
    Path("graph").write_text(graph)
def summary(tag):
    root=Path("stats")
    lines=(root/(tag+".log")).read_text(encoding="utf-8",errors="replace").splitlines()
    pending=[]
    rows=[]
    for line in lines:
        cols=line.split(",")
        if cols[0]=="FXC":pending.append(float(cols[1]))
        if cols[0]=="COMPILE":
            if not rows and len(pending)>1:
                print("Device initialization",pending[:-1]);pending=pending[-1:]
            assert len(pending)<=1,(cols,pending)
            module,pipeline=map(float,cols[3:])
            fxc=pending.pop() if pending else 0.
            assert fxc<=pipeline
            rows.append([*cols[1:3],module,fxc,pipeline,module+pipeline])
    assert len(rows)==(93 if tag=="reused" else 170) and not pending
    totals=[sum(col) for col in list(zip(*rows))[2:]]
    with (root/(tag+".csv")).open("w",newline="") as file:
        w=csv.writer(file)
        w.writerow(["shader","entry","module_ms","fxc_ms","pipeline_incl_fxc_ms","total_ms"])
        w.writerows(rows)
        w.writerow(["TOTAL",len(rows),*totals])
    print("Totals",totals)
    if tag=="main" and totals[-1]>3000:Path("retry-small").touch()
    import numpy as np
    y,x=np.indices((1080,1920))
    for f in (0,1):
        m=np.unpackbits(np.fromfile(root/tag/f"f{f}.bin",dtype="u1"),bitorder="big").reshape(x.shape)
        xx=(x+.5)*512/1920-.5-202-f*10
        yy=(y+.5)*512/1080-.5-264
        ideal=(xx**2*4+yy**2*2<39000) | ((xx-65)**2+(yy+104)**2<2700)
        iou=(m&ideal).sum()/(m|ideal).sum()
        print("Synthetic",tag,f,m.sum(),float(x[m>0].mean()),iou)
        assert iou>.9
if __name__=="__main__":
    arg=sys.argv[1]
    if arg=="instrument":instrument()
    elif arg=="small":smaller()
    else:summary(arg)
