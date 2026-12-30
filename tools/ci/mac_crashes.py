#!/usr/bin/env python3
"""The system's crash records of a test run on a Mac.

A test program that ends by a signal (SIGTRAP, SIGSEGV, SIGABRT) says nothing of where. macOS writes a record of
it, with every thread's stack, which goes with the machine. In a script or a workflow:

    python3 tools/ci/mac_crashes.py mark              before the tests
    python3 tools/ci/mac_crashes.py collect <folder>  after them, where one has failed

`collect` waits for a record that is still being written (`--wait`, 20 s), puts all of this run into the folder, and
prints of each what ended the program and what its threads were in. Names of users and what tells one computer from
another are taken out: the folder may be uploaded. Test programs built with `strip = false` have names in their
stacks (`--config profile.release.strip=false`). Ends with 0, also where there is none, and does nothing elsewhere.
"""

import argparse
import json
import os
import pathlib
import re
import sys
import tempfile
import time

MARK = pathlib.Path(os.environ.get("RUNNER_TEMP") or tempfile.gettempdir()) / "mac-crashes-mark"
# The user's programs, and services of the system (a video decoder runs in one).
PLACES = [pathlib.Path.home() / "Library/Logs/DiagnosticReports", pathlib.Path("/Library/Logs/DiagnosticReports")]
# What says whose computer it is, or which.
WHOSE = {"crashReporterKey", "bootSessionUUID", "sleepWakeUUID", "deviceIdentifierForVendor", "userID", "coalitionName",
         "responsibleProc", "trialInfo"}


def records(since, places):
    """The records written after `since`, oldest first."""
    found = []
    for place in places:
        try:
            found += [(f.stat().st_mtime, f) for f in place.glob("*.ips")]
        except OSError:
            continue
    return [f for when, f in sorted(found) if when >= since]


def without_names(text):
    """`text` without the names of users in its paths, as JSON writes them or plain."""
    return re.sub(r'(\\?/)Users(\\?/)(?!Shared\b)[^/\\"\s]+', r"\1Users\2someone", text)


def cleaned(text):
    """A record as it may be shown, and what is in it. (The first line is a heading, the rest the record.)"""
    heading, _, body = text.partition("\n")
    try:
        record = {k: v for k, v in json.loads(body).items() if k not in WHOSE}
        body = json.dumps(record, indent=1, ensure_ascii=False)
    except ValueError:
        record = {}
    return without_names(heading + "\n" + body), json.loads(without_names(json.dumps(record)))


def frame(record, at):
    image = (record.get("usedImages") or [{}])[at.get("imageIndex", 0)]
    where = at.get("symbol")
    where = f"{where} + {at.get('symbolLocation', 0)}" if where else f"+{at.get('imageOffset', 0):#x}"
    line = f" ({at['sourceFile']}:{at.get('sourceLine')})" if at.get("sourceFile") else ""
    return f"{image.get('name') or '?':28} {where}{line}"


def told(record):
    """In words: what ended the program, the thread it was, and the top of the others."""
    exception, end = record.get("exception") or {}, record.get("termination") or {}
    system = record.get("osVersion") or {}
    lines = [f"{record.get('procName')} on {system.get('train')} ({system.get('build')}): {exception.get('type')} {exception.get('signal')},"
             f" {end.get('indicator')}, thread {record.get('faultingThread')}"]
    # What a library of the system said before it gave up: "BUG IN CLIENT OF LIBDISPATCH: ..."
    for library, said in (record.get("asi") or {}).items():
        lines.append(f"  {library}: {' | '.join(said) if isinstance(said, list) else said}")
    for n, thread in enumerate(record.get("threads") or []):
        it = n == record.get("faultingThread") or thread.get("triggered")
        lines.append(f"  thread {n}{' (this one)' if it else ''} {thread.get('name') or ''} {thread.get('queue') or ''}".rstrip())
        lines += ["    " + frame(record, at) for at in (thread.get("frames") or [])[:40 if it else 6]]
    return "\n".join(lines)


def collect(to, since, wait, places=None):
    """Puts the records since then into the folder `to`; how many there are."""
    places, end = places or PLACES, time.time() + wait
    while not (found := records(since, places)) and time.time() < end:
        time.sleep(1)
    if found:
        # (It is written piece by piece, and another may follow.)
        time.sleep(min(3, wait))
        found = records(since, places)
        to.mkdir(parents=True, exist_ok=True)
    for file in found:
        try:
            text, record = cleaned(file.read_text(encoding="utf-8", errors="replace"))
        except OSError as error:
            print(f"{file.name}: {error}")
            continue
        (to / file.name).write_text(text, encoding="utf-8")
        words = told(record) if record else f"{file.name}: not readable"
        (to / f"{file.stem}.txt").write_text(words + "\n", encoding="utf-8")
        print("CRASH", words, flush=True)
    print(f"{len(found)} crash records", flush=True)
    return len(found)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("what", choices=["mark", "collect"])
    parser.add_argument("folder", nargs="?", type=pathlib.Path)
    parser.add_argument("--wait", type=float, default=20, help="seconds to wait for a record")
    args = parser.parse_args()
    if sys.platform != "darwin":
        return
    if args.what == "mark":
        MARK.write_text("")
        return
    if args.folder is None:
        parser.error("collect needs a folder")
    count = collect(args.folder, MARK.stat().st_mtime if MARK.exists() else 0, args.wait)
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as file:
            file.write(f"count={count}\n")


if __name__ == "__main__":
    main()
