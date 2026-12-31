"""Require the recorded slow sender path. Never inject a delay to satisfy it."""
from pathlib import Path
import sys


def baseline(path):
    compact = {}
    sent = {}
    snapshots = {}
    recent = {}
    for line in Path(path).read_text().splitlines():
        p = line.split()
        if not p:
            continue
        if p[0] == "DIR" and p[3:6] == ["client=artist0", "snapshot", "doc=DocKey(root)"]:
            snapshots[p[2]] = int(p[1])
        if p[0] not in ("JOIN", "UI") or len(p) != 7:
            continue
        start, end, us = map(int, p[1:4])
        thread, who, span = p[4:]
        if who == "bae-sync-io":
            if span == "dir.compact" and thread in snapshots and snapshots[thread] <= start:
                compact[thread] = (snapshots[thread], start, end)
            if span == "dir.send" and thread in compact:
                snapshot, begin, done = compact[thread]
                if snapshot <= start <= begin <= done <= end:
                    sent[thread] = end
        if us < 600_000:
            continue
        if span == "loro.oplog_vv":
            recent[thread] = (start, end, us, None)
        elif thread in recent:
            a, b, lock, receipt = recent[thread]
            if not start <= a <= b <= end:
                continue
            if span == "retention.record_readers":
                recent[thread] = (start, end, lock, us)
            if p[0] == "UI" and who == "artist0" and receipt and any(
                0 <= start - returned < 100_000 for returned in sent.values()
            ):
                print(f"CONTROL sender_us={us} record_readers_us={receipt} oplog_vv_us={lock}")
                return
    raise SystemExit("NOT_COVERED: no sender receipt blocked >=600 ms just after root replacement")


if __name__ == "__main__":
    baseline(sys.argv[1])
