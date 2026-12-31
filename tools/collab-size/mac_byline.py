from collections import Counter
import re
import sys
import subprocess

line = re.compile(r'^0x([0-9a-f]+)\s+(\d+)\s+\d+\s+(\d+)\s+')
path = re.compile(r'(?:^|/)((?:crates/bae-[^/]+|apps/bae|vendor/loro-internal)/src/.+?\.rs)$')
directory = re.compile(r'include_directories\[\s*(\d+)\] = "(.+)"')
file = re.compile(r'file_names\[\s*(\d+)\]')
entry = re.compile(r'\s*(name|dir_index):\s+(.+)')
dirs, files = {}, {}
total = Counter()
active = None
prev = None
headers = []
proc = subprocess.Popen(['xcrun', 'dwarfdump', '--debug-line', sys.argv[1]], stdout=subprocess.PIPE, text=True, errors='replace')
for row in proc.stdout:
    if len(headers) < 70:
        headers.append(row)
    if row.startswith('debug_line['):
        dirs, files, active, prev = {}, {}, None, None
        continue
    m = line.match(row)
    if m:
        start, ln, index = int(m[1], 16), int(m[2]), int(m[3])
        if prev is not None:
            pos, label, old = prev
            if label and old and start > pos and start-pos < 1024*1024:
                total[(label, old)] += start-pos
        prev = None if 'end_sequence' in row else (start, files.get(index), ln)
        continue
    m = directory.search(row)
    if m:
        dirs[int(m[1])] = m[2]
        continue
    m = file.search(row)
    if m:
        active = int(m[1])
        name = ''
        continue
    m = entry.match(row)
    if m and active is not None:
        if m[1] == 'name':
            name = m[2].strip().strip('"')
        elif m[1] == 'dir_index':
            label = dirs.get(int(m[2]), '') + '/' + name
            hit = path.search(label)
            if hit:
                files[active] = hit[1]
            active = None
print('debug coverage', len(total), sum(total.values()), proc.wait())
if not total:
    print(''.join(headers))
with open(sys.argv[2], 'w') as stream:
    for (name, n), size in sorted(total.items()):
        print(name, n, size, sep='\t', file=stream)
