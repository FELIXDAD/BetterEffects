#!/usr/bin/env python3
"""Lines of source in the full version and in `bae-cli`, tests apart.

Counts the Rust code of this repository that `cargo tree` says each program is made of
(blank and comment lines left out)."""
import collections, re, subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEST_ITEM = re.compile(r"^\s*#\[cfg\((test|all\(test\b.*)")
TEST_FILE = re.compile(r"(^|/)(tests?|benches|examples|acceptance)(/|\.rs$)|_tests?\.rs$")


def split(text):
    """Lines that are code, outside and inside `#[cfg(test)]` items."""
    code = tests = depth = 0
    inside = waiting = False
    for line in text.splitlines():
        bare = line.strip()
        if not inside and TEST_ITEM.match(line):
            inside = waiting = True
            depth = 0
        if bare and not bare.startswith("//"):
            if inside: tests += 1
            else: code += 1
        if inside:
            plain = re.sub(r'"(\\.|[^"\\])*"|\'(\\.|[^\'\\])\'|//.*', "", line)
            depth += plain.count("{") - plain.count("}")
            if waiting and "{" in plain: waiting = False
            elif waiting and bare.endswith(";"): inside = waiting = False
            if inside and not waiting and depth <= 0: inside = False
    return code, tests


def crates(program):
    names = subprocess.run(["cargo", "tree", "--locked", "-p", program, "-p", "bae-aex-runner", "-e", "normal", "--prefix", "none", "-f", "{p}"],
                           cwd=ROOT, capture_output=True, text=True, check=True).stdout
    ours = {m.group(1): Path(m.group(2)) for m in re.finditer(r"^(\S+) v\S+ .*?\((/[^)]*)\)", names, re.M)}
    return {name: folder for name, folder in ours.items() if "vendor" not in folder.relative_to(ROOT).parts}


def main():
    table = collections.defaultdict(lambda: [0, 0, 0, 0])
    for column, program in ((0, "bae"), (2, "bae-cli")):
        for name, folder in crates(program).items():
            for file in folder.rglob("*.rs"):
                code, tests = split(file.read_text("utf-8"))
                if TEST_FILE.search(file.relative_to(folder).as_posix()): code, tests = 0, code + tests
                table[name][column] += code; table[name][column + 1] += tests
    print("| crate | full | its tests | bae-cli | its tests |\n|---|---:|---:|---:|---:|")
    for name, row in sorted(table.items(), key=lambda r: -r[1][0]):
        print(f"| {name} |" + "".join(f" {n:,} |" for n in row))
    print("| **all** |" + "".join(f" {sum(r[i] for r in table.values()):,} |" for i in range(4)))


main()
