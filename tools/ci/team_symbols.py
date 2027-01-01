"""Compare equivalent builds. Keep code attribution separate from shipped bytes."""
from collections import Counter
import json
from pathlib import Path
import re
import sys


def load(root, key):
    names, counts, crates = Counter(), Counter(), Counter()
    source = json.loads((root / (key + ".json")).read_text())
    for item in source["functions"]:
        crate = item.get("crate") or "[unattributed]"
        name = re.sub(r"::h[0-9a-f]{16}$", "", item["name"])
        names[(crate, name)] += item["size"]
        counts[(crate, name)] += 1
        crates[crate] += item["size"]
    if not any(key.startswith("bae") for key in crates):
        raise SystemExit("missing Rust symbols")
    return names, counts, crates, source["text-section-size"]


def compare(directory, base, candidate):
    old_names, old_counts, old_crates, old_text = load(directory, base)
    new_names, new_counts, new_crates, new_text = load(directory, candidate)

    def changes(before, after):
        for key in sorted(set(before) | set(after),key=lambda k:(before[k]-after[k], k)):
            left, right = before[key], after[key]
            if right > left:
                yield key, left, right, right - left

    by_function = []
    for (crate, name), left, right, change in changes(old_names, new_names):
        old = old_counts[crate, name]
        new = new_counts[crate, name]
        by_function.append(dict(crate=crate,name=name,base=left,after=right,delta=change,
                                old_copies=old, new_copies=new, existing_crate=bool(old_crates[crate])))
    by_crate = [dict(crate=crate,base=left,after=right,delta=change)
                for crate,left,right,change in changes(old_crates,new_crates)]
    # A retained function can also get smaller if callers or inlining change.
    savings = [dict(crate=crate,name=name,base=left,after=right,saved=change)
               for (crate,name),right,left,change in changes(new_names,old_names)]
    return dict(base=base,candidate=candidate,base_text=old_text,after_text=new_text,
                delta_text=new_text-old_text,crates=by_crate[:20],functions=by_function[:20],savings=savings[:20],
                more_copies=[r for r in by_function if r["old_copies"] and r["new_copies"]>r["old_copies"]][:20],
                related=[r for r in by_function if any(s in r["name"] for s in
                ("serde_json","http_head","::http::","httparse::","tungstenite::","bae_hub::"))][:60])


if __name__ == "__main__":
    path = Path(sys.argv[1])
    output = Path(sys.argv[2])
    report = [compare(path,"app",candidate) for candidate in sys.argv[3:]]
    if {"original","service"}.issubset(sys.argv[3:]):
        report.append(compare(path,"original","service"))
    output.write_text(json.dumps(report,indent=2))
    for row in report:
        print("CODE_DELTA",row["candidate"],row["delta_text"])
