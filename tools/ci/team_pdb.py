"""Attribute an existing MSVC release build. Never upload the original PDB."""
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys


def legacy(name):
    if not name.startswith("_ZN"):
        return name
    parts = []
    rest = name[3:]
    while match := re.match(r"[0-9]+", rest):
        pos = len(match.group())
        end = pos + int(match.group())
        parts.append(rest[pos:end])
        rest = rest[end:]
    if not parts or not rest.startswith("E"):
        return name
    name = "::".join(parts).replace("..", "::")
    for enc, plain in [("LT", "<"), ("GT", ">"), ("C", ","), ("RF", "&"),
                       ("LP", "("), ("RP", ")"), ("SP", "@"), ("BP", "*")]:
        name = name.replace("$" + enc + "$", plain)
    return re.sub(r"\$u([0-9a-f]{2,6})\$", lambda x: chr(int(x.group(1),16)), name)


def layout(exe):
    data = exe.read_bytes()
    pe = struct.unpack_from("<I", data, 60)[0]
    assert data[pe:pe+4] == b"PE\0\0"
    count, extra = struct.unpack_from("<H12xH", data, pe+6)
    sizes = {}
    lo = hi = 0
    for i in range(count):
        name, size, rva, raw, start = struct.unpack_from("<8sIIII", data, pe+24+extra+40*i)
        if name.rstrip(b"\0") == b".text":
            lo, hi = rva, rva + size
        if name.rstrip(b"\0") == b".pdata":
            # x64 runtime function records cover most non-leaf functions.
            for off in range(start, start + min(raw, size) - 11, 12):
                begin, end, _ = struct.unpack_from("<III", data, off)
                if end > begin:
                    sizes[begin] = end - begin
    assert hi > lo
    return lo, hi, sizes


def symbols(exe, lo, hi):
    u32, u64, ptr = c.c_uint32, c.c_uint64, c.c_void_p

    class Info(c.Structure):
        _fields_ = [
            ("size_of_struct",u32), ("type",u32), ("reserved",u64*2),
            ("index",u32), ("length",u32), ("base",u64), ("flags",u32),
            ("value",u64), ("address",u64), ("register",u32), ("scope",u32),
            ("tag",u32), ("count",u32), ("max_count",u32), ("name",c.c_wchar*1),
        ]

    dbg = c.WinDLL("dbghelp", use_last_error=True)
    callback = c.WINFUNCTYPE(w.BOOL, c.POINTER(Info),u32,ptr)
    dbg.SymInitializeW.argtypes = [ptr,w.LPCWSTR,w.BOOL]
    dbg.SymLoadModuleExW.argtypes = [ptr,ptr,w.LPCWSTR,w.LPCWSTR,u64,u32,ptr,u32]
    dbg.SymLoadModuleExW.restype = u64
    dbg.SymEnumSymbolsW.argtypes = [ptr,u64,w.LPCWSTR,callback,ptr]
    dbg.SymCleanup.argtypes = [ptr]
    # Explicit local lookup path. Suppress prompts and ignore environment servers.
    dbg.SymSetOptions(0x00001000 | 0x00000200 | 0x00080000)
    handle = c.c_void_p(id(dbg))
    if not dbg.SymInitializeW(handle,str(exe.parent),False):
        raise c.WinError(c.get_last_error())
    records = {}
    try:
        base = dbg.SymLoadModuleExW(handle,None,str(exe),None,0,0,None,0)
        if not base:
            raise c.WinError(c.get_last_error())

        @callback
        def visit(p, length, context):
            info = p.contents
            pos = info.address - base
            if lo <= pos < hi and info.count:
                name = c.wstring_at(c.addressof(info)+Info.name.offset,info.count)
                if pos not in records or name.startswith(("_ZN","_R")):
                    records[pos] = (name, info.length or length)
            return True

        if not dbg.SymEnumSymbolsW(handle,base,"*",visit,None):
            raise c.WinError(c.get_last_error())
    finally:
        dbg.SymCleanup(handle)
    return records


def collect(exe):
    lo, hi, sizes = layout(exe)
    records = symbols(exe,lo,hi)
    addresses = sorted(records)
    names = [legacy(records[a][0]) for a in addresses]
    demangler = shutil.which("llvm-cxxfilt")
    if demangler and any(n.startswith("_R") for n in names):
        subset = [n for n in names if n.startswith("_R")]
        proc = subprocess.run([demangler],input="\n".join(subset)+"\n",text=True,
                              encoding="utf-8",capture_output=True,check=False)
        if proc.returncode == 0:
            mapping = dict(zip(subset,proc.stdout.splitlines()))
            names = [mapping.get(n,n) for n in names]
    rows = []
    estimated = 0
    for pos, end, name in zip(addresses,addresses[1:]+[hi],names):
        length = sizes.get(pos) or records[pos][1]
        if not length:
            estimated += 1
        # Identical code folding can assign several names to the same address.
        # Count each address once and bound estimates by the next symbol.
        length = min(length or end-pos, end-pos)
        match = re.match(r"^_?<?([a-zA-Z][a-zA-Z0-9_]+)::", name)
        crate = match.group(1) if match else None
        rows.append(dict(name=name,crate=crate,size=length))
    print("PDB_RANGE_COUNT",len(rows),"INFERRED",estimated)
    return {"text-section-size":hi-lo, "functions":rows, "inferred":estimated}


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    assert exe.with_suffix(".pdb").is_file()
    Path(sys.argv[2]).write_text(json.dumps(collect(exe)))
