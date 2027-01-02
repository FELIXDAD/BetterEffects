"""Summarize one continuous gesture in a BAE_VIEW_TIMING CSV trace.

Use a new trace file for each run. Specify --start and --end in seconds
since the first trace event. Spans overlap across render and window threads.
Raster counts new default-renderer textures, including a fallback under Cycles.
Measure raster in solid mode, and Cycles in rendered mode.
"""
import argparse
import csv
from statistics import mean


def new_pictures(rows, key):
    # A texture can arrive during an occluded redraw. Count only the last
    # replacement before each successful present, never the number of polls.
    pending = False
    count = 0
    for row in rows:
        pending |= bool(row[key])
        if pending and row.get("presented", 1):
            count += 1
            pending = False
    return count


def report(rows):
    if len(rows) < 2:
        raise ValueError("Select an interval with at least two recorded redraws")
    span = (rows[-1]["elapsed_us"] - rows[0]["elapsed_us"]) / 1e6
    if span <= 0:
        raise ValueError("Expected one continuous run")
    rows = rows[1:]
    shown = sum(row.get("presented", 1) for row in rows)
    print(f"{span:.3f} s, {len(rows)} redraws, {shown} presented ({shown / span:.1f}/s)")
    for name, key in [("Raster", "raster"), ("Cycles", "shown")]:
        if key in rows[0]:
            updates = new_pictures(rows, key)
            print(f"{name}: {updates} fresh pictures ({updates / span:.1f}/s)")
    for key in rows[0]:
        if key.endswith("_us") and key != "elapsed_us":
            print(f"{key[:-3]:>10} {mean(row[key] for row in rows) / 1000:7.3f} ms/redraw")
    print(f"Mean mesh draws per redraw: {mean(row['draws'] for row in rows):.1f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace")
    parser.add_argument("--start", type=float, default=0)
    parser.add_argument("--end", type=float, default=float("inf"))
    args = parser.parse_args()
    with open(args.trace, encoding="utf-8-sig", newline="") as stream:
        report([
            {k: int(v) for k, v in row.items()}
            for row in csv.DictReader(stream)
            if args.start <= int(row["elapsed_us"]) / 1e6 <= args.end
        ])
