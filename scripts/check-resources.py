#!/usr/bin/env python3
"""Guard against the v1.0.1 Actions build shipping with no icon:
rc.exe is not on PATH on GitHub Actions, the old build.rs only
warned, and the release exe had no .rsrc icon/manifest at all
(Explorer showed a generic icon) while local mingw builds were fine.

Run after every release build; fail loudly unless the PE resource
directory holds the 7 PNG icon entries, the icon group, and the
manifest.

Usage: check-resources.py path/to/lightMusic.exe
"""
import struct
import sys

RT_ICON = 3
RT_GROUP_ICON = 14
RT_MANIFEST = 24
EXPECTED_ICONS = 7
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def resources(path):
    d = open(path, "rb").read()
    pe = struct.unpack_from("<I", d, 0x3C)[0]
    nsec = struct.unpack_from("<H", d, pe + 6)[0]
    opt = pe + 24
    dd = opt + 112  # PE32+ data directories
    rsrc_rva, _ = struct.unpack_from("<II", d, dd + 16)  # resource dir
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

    found = []  # (type, name, data bytes)

    def walk(dir_rva, rtype, name):
        o = r2o(dir_rva)
        named, ids = struct.unpack_from("<HH", d, o + 12)
        for i in range(named + ids):
            entry, target = struct.unpack_from("<II", d, o + 16 + i * 8)
            ident = entry & 0x7FFFFFFF
            if target >> 31:  # subdirectory
                walk(rsrc_rva + (target & 0x7FFFFFFF),
                     ident if rtype is None else rtype,
                     ident if rtype is not None and name is None else name)
            else:  # data entry
                do = r2o(rsrc_rva + target)
                data_rva, size = struct.unpack_from("<II", d, do)
                start = r2o(data_rva)
                found.append((rtype, name, d[start:start + size]))

    if rsrc_rva:
        walk(rsrc_rva, None, None)
    return found


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    res = resources(sys.argv[1])
    icons = [data for t, _n, data in res if t == RT_ICON]
    groups = [data for t, _n, data in res if t == RT_GROUP_ICON]
    manifests = [data for t, _n, data in res if t == RT_MANIFEST]
    problems = []
    if len(icons) != EXPECTED_ICONS:
        problems.append(f"{len(icons)} RT_ICON entries, expected {EXPECTED_ICONS}")
    if not all(data.startswith(PNG_MAGIC) for data in icons):
        problems.append("an RT_ICON entry is not a PNG")
    if not groups:
        problems.append("no RT_GROUP_ICON (Explorer shows a generic icon)")
    if not manifests:
        problems.append("no RT_MANIFEST (visual styles/DPI lost)")
    if problems:
        print(f"FAIL: {sys.argv[1]}: " + "; ".join(problems))
        print("Resource compilation was skipped or failed. Rebuild; "
              "build.rs must fail loudly instead of warning.")
        return 1
    print(f"OK: {sys.argv[1]} has {len(icons)} PNG icons, "
          f"{len(groups)} icon group, {len(manifests)} manifest")
    return 0


if __name__ == "__main__":
    sys.exit(main())
