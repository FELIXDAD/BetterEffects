from collections import Counter
import subprocess as sp
from pathlib import Path
p='docs/reference/ae/plugin-interface.tsv'
def rows(t):
    return {tuple(f[:4]):f[4:] for f in (line.split('\t') for line in t.splitlines()[1:])}
prior=rows(sp.check_output(['git','show','HEAD:'+p],text=True))
actual=rows(Path(p).read_text())
print(Counter(v[0] for v in actual.values()))
diff=[]
for k,v in actual.items():
    if k[1]=='AEGP RenderQueue Monitor Suite' or k[1] in ('PF_CustomUIInfo','PF_StylusEventInfo','PF_PointerEventInfo') or k[3] in ('value_str','value_desc','useExponent','exponent','horiz_offset','evt_in_flags') or k[3].startswith('PF_Arbitrary_'):
        if v[:2]!=prior[k][:2]:
            diff.append((k,v,prior[k]))
assert not diff,diff
