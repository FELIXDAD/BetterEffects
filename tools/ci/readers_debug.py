"""Temporary test-only Debug for complete before/after field comparisons."""
from pathlib import Path
import re
for package in ['model', 'motion', 'agent', 'package']:
    for path in Path('crates/bae-'+package+'/src').rglob('*.rs'):
        text = path.read_text()
        names = set(re.findall(r'\bread_command_params!\((\w+)\s*\{', text))
        if package == 'motion':
            names.update('ExpressionEdit BakedKey BakeItem ReloadItem NewPresetLayer PointNull CreateLayerParams Axes'.split())
        for name in sorted(names):
            pat = r'#\[derive\(([^\n]*)\)\](?=(?:\s*#\[[^\]]+\])*\s*(?:pub )?(?:struct|enum) '+name+r'\b)'
            text = re.sub(pat, lambda m: m[0] if "Debug" in m[1] else '#[derive(Debug, '+m[1]+')]', text)
        if text != path.read_text():
            path.write_text(text)
path = Path('crates/bae-model/tests/support/reader.rs')
s = path.read_text().replace('fields: &[(&str, Value)]) {','fields: &[(&str, Value)]) where C::Params: std::fmt::Debug {')
s = s.replace('accepted +=', 'assert_eq!(format!("{expected:?}"), format!("{actual:?}"), "{}: {input}", C::ID);\n        accepted +=')
path.write_text(s)
