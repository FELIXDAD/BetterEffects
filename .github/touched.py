import os,json,re,sys
edit={}
for s in open(sys.argv[2] if len(sys.argv)>2 else '.github/delta.txt',encoding='utf-8'):
    if s.startswith('+++ b/'):
        f=s[6:].strip()
        edit[f]=set()
    elif s.startswith('@@'):
        line,n=re.search(r'\+(\d+)(?:,(\d+))? ',s).groups()
        edit[f].update(range(int(line),int(line)+int(n or 1)))
bad=others=0
for row in open(sys.argv[1], encoding="utf-8"):
    compiler=json.loads(row)
    if compiler['reason']!='compiler-message':continue
    item=compiler['message']
    if item['level'] not in ('error','warning'): continue
    def changed(span):
        return span['is_primary'] and not edit.get(os.path.normpath(span['file_name']).replace('\\','/'),set()).isdisjoint(range(span['line_start'],span['line_end']+1))
    if item['level']=='error' or any(map(changed,item['spans'])):
        print(item['rendered'])
        bad+=1
    else:others+=1
print(bad,'errors or warnings on changed lines,',others,'warnings elsewhere')
sys.exit(bool(bad))
