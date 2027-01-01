import struct, pathlib
old, new = map(pathlib.Path, ('baseline', 'trial'))
assert {p.name for p in old.iterdir()} == {p.name for p in new.iterdir()}
assert len(list(old.iterdir())) == 56
bad = total = 0
for name in sorted(p.name for p in old.iterdir()):
    a, b = ((directory/name).read_bytes() for directory in (old,new))
    assert len(a) == len(b) == 275*145*16
    total += len(a)//16
    if a == b:
        continue
    different = sum(a[i:i+16] != b[i:i+16] for i in range(0,len(a),16))
    diff = max(abs(x[0]-y[0]) for x,y in zip(struct.iter_unpack('<f',a),struct.iter_unpack('<f',b)))
    print(name, different, diff, flush=True)
    bad += different
print("different pixels",bad,"of",total)
assert not bad
