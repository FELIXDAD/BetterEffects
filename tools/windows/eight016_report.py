"""Report only the measured properties, omitting VM identifiers."""
import json
import os
from pathlib import Path

root = Path("results")
def read(name):
    file = root/name
    return json.loads(file.read_text(encoding="utf-8-sig")) if file.exists() else {}

lines = ["# Windows release comparison", ""]
before, after = [read(f"sizes/{label}.json") for label in ("before","after")]
if before and after:
    assert before["target"] == after["target"]
    for tag, item in (("7b2d4eb1837",before),("eight combined",after)):
        lines.append("- {} — {:,} bytes ({:.4f} MiB)".format(tag,item["bytes"],item["bytes"]/1048576))
    lines.append("- Change {:+,} bytes".format(after["bytes"]-before["bytes"]))
    lines.append("- Headroom {:+,} bytes".format(after["headroom_bytes"]))
else:
    lines.append("Missing size report")
lines.extend(["", "## Native desktop", ""])
ok = True
for label in ("old-title","old-folded","title","folded","xyz","panel"):
    result = read(label+"/report.json")
    ok = ok and result.get("ok",False)
    lines.append("- "+label+" — "+json.dumps(result,ensure_ascii=False))
report = "\n".join(lines)+"\n"
print(report)
(root/"report.md").write_text(report,encoding="utf8")
with open(os.environ["GITHUB_STEP_SUMMARY"],"a",encoding="utf8") as file:
    file.write(report)
assert ok and before and after
