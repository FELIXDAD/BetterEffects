"""Build the offline Roto model ZIP from reviewed, precomputed inputs."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

NAME = "BAE-ROTO-1.0.0-etam-ti512.zip"
WEIGHTS = 37_473_512
DIMS = 1360
SOURCE = {
    "weights.f16": "544aa5c1f5658e939cd6ec7382a92ee288c7f7bcba2b05b3c0978aa999678605",
    "dims.bin": "74f5dde3d3193a0b8f010447e8408c367f8115b6f76a2a85cf7c9799a7e77462",
    "LICENSE": "c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4",
}
# Digest of the source schedule followed by every referenced kernel in path order.
PROGRAM = {
    "mixed": "d252133b1f3b0f8d99e71061d7c850c7e91d83523cf33177bcd132b825ea9f50",
    "fp32": "74b796bbc98343b5d535c568c769c51228e9e6cb95a1f30aebbda2c12389586e",
}
SECTIONS = ("trunk cond mem1 mem2 mem3 mem4 mem5 mem6 mem7 mem8 decoder guided "
            "free encode hd sd").split()
SCRATCH = ("rgb info seed bits bank start low dense neck.norm1 "
           "tmp0 tmp1 tmp2 tmp3 tmp4 tmp5 tmp6 tmp7 tmp8").split()


def require(ok, what):
    if not ok:
        raise ValueError(what)


def checked(name, path):
    raw = path.read_bytes()
    require(sha256(raw).hexdigest() == SOURCE[name], name)
    return raw


class Graph:
    def __init__(self, root):
        self.root = root
        self.buffers = {}
        self.indices = {}
        self.shaders = []
        self.ops = []
        self.starts = {}

    def buffer(self, name, size, kind=0, offset=0):
        require(name not in self.buffers and 0 < size <= 34_078_720 and size % 4 == 0, name)
        limit = (0, WEIGHTS, WEIGHTS, DIMS)[kind]
        span = size // 2 if kind == 2 else size
        require(offset >= 0 and offset % 4 == 0, name)
        require(offset + span <= limit if kind else offset == 0, name)
        self.buffers[name] = (len(self.buffers), struct.pack("<III", kind, size, offset))

    def shader(self, name):
        if name not in self.indices:
            match = re.fullmatch(r"(?:mixed/whole|shared|k)/([0-9a-f]{16})\.wgsl", name)
            require(match, name)
            src = (self.root / name).read_bytes()
            require(sha256(src).hexdigest()[:16] == match[1], name)
            require(0 < len(src) <= 4096 and b"\0" not in src, name)
            src.decode("utf-8")
            self.indices[name] = len(self.shaders)
            self.shaders.append(src)
        return self.indices[name]

    def op(self, row):
        _, name, x, y, z, *args = row
        groups = list(map(int, (x, y, z)))
        require(all(0 < n <= 8192 for n in groups), name)
        require(0 < len(args) <= 6 and all(a in self.buffers for a in args), name)
        index = self.shader(name)
        require(self.shaders[index].count(b"@binding(") == len(args), name)
        bindings = [self.buffers[a][0] for a in args]
        fields = [index, *groups, len(args), *bindings]
        self.ops.append(struct.pack("<12H", *fields, *([0] * (12 - len(fields)))))

    def encode(self, mode, source):
        rows = [s.split() for s in source.decode("ascii").splitlines()]
        require(rows[0] == ["mode", mode], mode)
        scratch = [r for r in rows if r[0] == "empty"]
        require([r[1] for r in scratch] == SCRATCH, "scratch")
        for _, name, size in scratch:
            self.buffer(name, int(size))
        for row in rows:
            if row[0] == "data":
                _, name, size, file, offset, action = row
                kinds = {("data/ready.f16", "copy"): 1, ("data/ready.f16", "expand"): 2,
                         ("dims", "copy"): 3}
                require((file, action) in kinds, name)
                self.buffer(name, int(size), kinds[file, action], int(offset))
            elif row[0] == "section":
                require(row[1] not in self.starts, row[1])
                self.starts[row[1]] = len(self.ops)
            elif row[0] == "op":
                self.op(row)
            else:
                # The benchmark's input sequence, output path and checks are not a runtime API.
                require(row[0] in ("empty", "mode", "sequence", "check"), row[0])
        require(list(self.starts) == SECTIONS, "sections")
        digest = sha256(source)
        for name in sorted(self.indices):
            src = self.shaders[self.indices[name]]
            digest.update(struct.pack("<I", len(src)))
            digest.update(src)
        require(digest.hexdigest() == PROGRAM[mode], mode)
        counts = len(self.buffers), len(self.shaders), len(self.ops)
        require(counts == ((461, 172, 1179) if mode == "mixed" else (546, 93, 1179)), mode)
        out = bytearray(struct.pack("<8s4I", b"BAEROT01", int(mode == "fp32"), *counts))
        out += struct.pack("<17I", *self.starts.values(), len(self.ops))
        out += b"".join(record for _, record in self.buffers.values())
        out += b"".join(self.ops)
        for src in self.shaders:
            out += struct.pack("<I", len(src)) + src + bytes(-len(src) % 4)
        return bytes(out)


def write(dst, files, official):
    # Match bae_delta::Packed. The complete ZIP is authenticated by xtask sign.
    sums = {k: sha256(v).hexdigest()[:16] for k, v in files.items()}
    manifest = json.dumps({"official": official, "files": sums}, sort_keys=True, separators=(",", ":"))
    entries = dict(files, **{"files.json": manifest.encode()})
    with ZipFile(dst, "x") as archive:
        for name, data in sorted(entries.items()):
            info = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data, compress_type=ZIP_DEFLATED, compresslevel=6)
    with ZipFile(dst) as archive:
        require(archive.namelist() == sorted(entries), "entries")
        for name, data in entries.items():
            require(archive.read(name) == data, name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("weights", "license", "mixed", "fp32", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--official", action="store_true", help="For the release maintainer only")
    args = parser.parse_args()
    files = {
        "weights.f16": checked("weights.f16", args.weights),
        "dims.bin": checked("dims.bin", args.fp32 / "dims"),
        "LICENSE": checked("LICENSE", args.license),
        "CREDITS.md": Path(__file__).with_name("CREDITS.md").read_text(encoding="utf-8").encode(),
        "mixed.bin": Graph(args.mixed).encode("mixed", (args.mixed / "mixed/whole/bundled").read_bytes()),
        "fp32.bin": Graph(args.fp32).encode("fp32", (args.fp32 / "graph").read_bytes()),
    }
    dst = args.out / NAME
    write(dst, files, args.official)
    print(dst.name, dst.stat().st_size, sha256(dst.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
