from pathlib import Path
import json
import os

out = Path("results")
result = ["## User presets", "", "| Group | Case | Offered | Saved | Visible | Reloaded | Expected | Result |",
          "| --- | --- | --- | --- | --- | --- | --- | --- |"]
for group in ["old-scan", "folders-scan", "folders", "old", "new"]:
    file = out/group/"report.json"
    if not file.exists():
        result.append(f"| {group} | No result | | | | | | Failed |")
        continue
    for case, r in json.loads(file.read_text(encoding="utf-8")).items():
        row = [group, case, r.get("offered",""),r.get("saved",""),r.get("visible",""),r.get("read",r.get("count","")),r.get("expected",""),r.get("error","pass" if r.get("ok") else "incomplete")]
        result.append("| "+" | ".join(str(x).replace("|","/").replace("\n"," ")[:150] for x in row)+" |")
result.extend(["","| Release | Bytes | Change |","| --- | ---: | ---: |"])
previous = None
for label in ("old","folders","new"):
    file = out/"sizes"/(label+".json")
    if file.exists():
        size = json.loads(file.read_text(encoding="utf-8"))["bytes"]
        delta = "base" if previous is None else f"{size-previous:+d}"
        result.append(f"| {label} | {size} | {delta} |")
        previous = size
report = "\n".join(result)+"\n"
(out/"report.md").write_text(report,encoding="utf-8")
with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
    file.write(report)
