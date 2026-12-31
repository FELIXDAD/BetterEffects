"""Switch just the requested production packages in this runner checkout."""
from pathlib import Path
import re
import sys

groups = {
    "base": [],
    "ae": ["interop-ae"],
    "sync": ["sync"],
    "host": ["host", "catalog", "prefs", "i18n", "actions"],
}
path = Path("Cargo.toml")
data = path.read_text(encoding="utf-8")
for package in groups[sys.argv[1]]:
    pattern = r'(\[profile.release.package.bae-' + re.escape(package) + r'\]\nopt-level = )"s"'
    data, count = re.subn(pattern, r'\1"z"', data)
    assert count == 1, package
if sys.argv[1] != "base":
    path.write_text(data, encoding="utf-8")
# Reuse the repository's synthetic AEP and deterministic in-memory transport.
src = Path("crates/bae-interop-ae/tests/write_aep.rs").read_text(encoding="utf-8")
fixture = src[:src.index("/// Folders in folders")]
fixture = fixture.replace('#[path = "aep/render_queue.rs"]\nmod render_queue;', '')
assert 'fn example()' in fixture and 'mod render_queue' not in fixture
example = Path("crates/bae-host/examples/profile_probe.rs")
example.parent.mkdir(exist_ok=True)
example.write_text(fixture + Path("profile_probe.rs").read_text(encoding="utf-8"), encoding="utf-8")
