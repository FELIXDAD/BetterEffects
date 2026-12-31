"""Emit separate, verifiable size and timing summaries, including all three trials."""
from collections import defaultdict
import json
import os
from pathlib import Path
import re
from statistics import median
import sys

root = Path(os.environ["RUNNER_TEMP"])
reports = root / "profiles"
measure = root / "timings"
variants = ("base", "ae", "sync", "host", "params")
assert (reports / "revision.txt").read_text().strip() == os.environ["GITHUB_SHA"]
assert (reports / "baseline.txt").read_text().strip() == os.environ["BAE_BUILD_SHA"]
sizes = {v: json.loads((reports / f"{v}.json").read_text())["bytes"] for v in variants}


def size_report():
    print("### Windows release from v0.2.15\n")
    print("|Variant|Bytes|Saved bytes|Saved KiB|Room under 52 MiB (bytes)|")
    print("|---|---:|---:|---:|---:|")
    for v, size in sizes.items():
        saved = sizes["base"] - size
        print(f"|{v}|{size:,}|{saved:,}|{saved / 1024:.1f}|{52 * 1024**2 - size:,}|")
    print("\nEach row is independent. The params row covers only the 20 commands tested.")
    if sizes["base"] != 53350912:
        print("\n**Check baseline drift against 53,350,912 B before counting savings.**")


def paired(title, rows, labels, fields):
    assert set(rows) == set(labels)
    print(f"\n### {title}\n")
    print("|Metric|Variant|Trials 1 / 2 / 3|Median|vs base|Slower rounds|")
    print("|---|---|---:|---:|---:|---:|")
    for field in fields:
        base = rows["base"][field]
        for label in labels:
            values = rows[label][field]
            assert len(values) == len(base) == 3, (field, label, values)
            sign = -1 if field == "shown_fps" else 1
            slower = sum(sign * (b - a) > 0 for a, b in zip(base, values))
            delta = f"{(median(values) / median(base) - 1) * 100:+.2f}%" if median(base) else "—"
            raw = " / ".join(f"{n:.3f}" for n in values)
            print(f"|{field}|{label}|{raw}|{median(values):.3f}|{delta}|{slower}/3|")


def probes(file, labels, keys):
    rows = defaultdict(lambda: defaultdict(list))
    for line in (measure / file).read_text().splitlines():
        if line.strip() in labels:
            label = line.strip()
        if line.startswith(("exchange ", "files ", "commands ", "mixed ")):
            for key, value in re.findall(r"(\w+)=(\d+)", line):
                if key in ("count", "changes", "layers"):
                    assert int(value) == (1000 if key == "layers" else 10000)
                if key.endswith("_us"):
                    rows[label][key[:-3] + "_ms"].append(int(value) / 1000)
    paired(file, rows, labels, keys)


def desktop():
    data = json.loads((root / "probe/data.json").read_text())
    reference = data["base"][0]["hashes"]
    assert len(reference) == 16
    rows = defaultdict(lambda: defaultdict(list))
    for name, trials in data.items():
        for trial in trials:
            assert trial["hashes"] == reference
            for key, value in trial.items():
                if key != "hashes":
                    rows[name][key].append(value)
    paired("Desktop and export", rows, variants, (
        "start_ms", "open_ms", "shown_fps", "display_ms", "play_ms", "work_ms",
        "worst_ms", "skipped", "mismatch", "export_ms", "render_ms"))
    print("\nAll 16 PNG hashes match on all 15 exports. Higher shown_fps is better.")
    print("Inspect the raw values and playback screenshots before deciding.")


if sys.argv[1] == "size":
    size_report()
elif sys.argv[1] == "probes":
    probes("times.log", variants[:-1], ("ae_read_ms", "ae_save_ms", "native_read_ms",
                                       "native_save_ms", "sent_ms", "received_ms", "sum_ms"))
    probes("commands.log", ("base", "params"), ("batch_ms", "mixed_ms"))
elif sys.argv[1] == "window":
    desktop()
