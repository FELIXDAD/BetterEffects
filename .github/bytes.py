from pathlib import Path
lines=[line.split() for line in Path('results/bytes.txt').read_text().splitlines()]
assert len(lines)==6
data={(tag,name):int(count) for tag,name,count in lines}
for name in ['bae','bae-aex-runner']:
    a,b,c=[data[(tag,name)] for tag in ['base','twenty','batch']]
    assert min(a,b,c)>1000000
    print(name, "base",a,"twenty",b,"change",b-a,"batch",c,"change",c-a,"C only",c-b)
