import re,sys
s=open(sys.argv[1]).read(); out=['#include <stdint.h>','#include <stddef.h>','#include <stdbool.h>']; seen=set()
for m in re.finditer(r'^(?!static|typedef|#|@|//|\s)([A-Za-z_][\w<>* ]*?[\s*]+)(bae_\w+)\s*\(([^)]*)\)\s*\{',s,re.M|re.S):
    if m[2] not in seen: seen.add(m[2]); out.append((f'void {m[2]}(void) {{}}' if m[1].strip()=='void' else f'long {m[2]}(void) {{ return 0; }}'))
open(sys.argv[1],'w').write('\n'.join(out)+'\n')
