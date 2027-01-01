from pathlib import Path
import collections,re,subprocess,sys
out,exe=map(Path,sys.argv[1:])
debug=exe.with_suffix(".dSYM")
if not debug.exists():
    debug=next(exe.parent.rglob("bae*.dSYM"))
paths={}
dirs={}
sizes=collections.Counter()
pending=None
target=re.compile(r'(?:^|/)((?:crates/bae-[^/]+|apps/bae)/src/.*?\.rs)$')
lines=subprocess.Popen(["xcrun","dwarfdump","--debug-line",str(debug)],stdout=subprocess.PIPE,text=True,errors="replace")
for row in lines.stdout:
    if "debug_line[" in row:
        paths.clear();dirs.clear();pending=None
    if m:=re.search(r'include_directories\[\s*(\d+)\]\s*=\s*"([^"]+)"',row):
        dirs[int(m[1])]=m[2]
    elif m:=re.search(r'file_names\[\s*(\d+)\]',row):
        idx=int(m[1])
    elif m:=re.search(r'^\s*name:\s*"([^"]+)"',row):
        path=m[1]
    elif m:=re.search(r'^\s*dir_index:\s*(\d+)',row):
        name=target.search(dirs.get(int(m[1]),'')+'/'+path)
        paths[idx]=name[1] if name else None
    elif m:=re.match(r'^0x(\w+)\s+(\d+)\s+\d+\s+(\d+)',row):
        a=int(m[1],16)
        if pending:
            start,name,line=pending
            if name and line and start<a: sizes[name,line]+=a-start
        pending=None if 'end_sequence' in row else (a,paths.get(int(m[3])),int(m[2]))
assert lines.wait()==0 and sizes
with (out/'byline.tsv').open('w') as f:
    for (name,line),n in sorted(sizes.items()):print(name,line,n,sep='\t',file=f)
