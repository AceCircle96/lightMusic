#!/usr/bin/env python3
"""Guard against the v1 startup crash: a stale incremental relink
(after switching zig cc -> mingw) produced an exe whose import table
was missing the Rust std allocator's raw-dylib kernel32 imports
(GetProcessHeap/HeapAlloc/HeapFree/FormatMessageW). Calls jumped to
the import *name strings* in .idata -> 0xc0000005 before any window.

Run after every release build; fail loudly if any required import
is absent from the PE import table.

Usage: check-imports.py path/to/lightMusic.exe
"""
import struct
import sys

REQUIRED = {"GetProcessHeap", "HeapAlloc", "HeapFree", "FormatMessageW"}


def import_names(path):
    d = open(path, "rb").read()
    pe = struct.unpack_from("<I", d, 0x3C)[0]
    nsec = struct.unpack_from("<H", d, pe + 6)[0]
    opt = pe + 24
    dd = opt + 112  # PE32+ data directories
    imp_rva, _ = struct.unpack_from("<II", d, dd + 8)
    secs = []
    so = opt + struct.unpack_from("<H", d, pe + 20)[0]
    for i in range(nsec):
        vs, va, rs, rp = struct.unpack_from("<IIII", d, so + i * 40 + 8)
        secs.append((va, vs, rp, rs))

    def r2o(r):
        for va, vs, rp, rs in secs:
            if va <= r < va + max(vs, rs):
                return rp + r - va
        raise ValueError(f"RVA {r:#x} not in any section")

    def cstr(r):
        o = r2o(r)
        return d[o : d.index(b"\0", o)].decode()

    names = set()
    o = r2o(imp_rva)
    while True:
        ilt, _ts, _fwd, nr, _iat = struct.unpack_from("<IIIII", d, o)
        if not ilt and not nr:
            break
        t = r2o(ilt)
        i = 0
        while True:
            v = struct.unpack_from("<Q", d, t + i * 8)[0]
            if not v:
                break
            if not v >> 63:
                names.add(cstr(v + 2))
            i += 1
        o += 20
    return names


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    names = import_names(sys.argv[1])
    missing = REQUIRED - names
    if missing:
        print(f"FAIL: {sys.argv[1]} missing imports: {sorted(missing)}")
        print("This exe would crash at startup (0xc0000005). Rebuild clean.")
        return 1
    print(f"OK: {sys.argv[1]} has all {len(REQUIRED)} allocator imports "
          f"({len(names)} imports total)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
