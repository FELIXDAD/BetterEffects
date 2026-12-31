import json,sys
errors = count = 0
for row in open(sys.argv[1]):
    compiler = json.loads(row)
    if compiler['reason'] != 'compiler-message':
        continue
    item=compiler['message']
    if item['level'] not in ('error','warning'): continue
    for span in item['spans']:
        if not span['is_primary']: continue
        file=span['file_name']
        if item['level']=='error' or file.endswith(('examples/tracker_answers.rs','src/aegp/register.rs','tests/stays.rs')):
            print(item['rendered'])
            errors+=1
        else:
            count+=1
print(errors, 'diagnostics in the changed files,', count, 'warnings outside them (unsupported Linux platform)')
sys.exit(bool(errors))
