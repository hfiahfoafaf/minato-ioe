#!/usr/bin/env python3
"""Read-only PyInstaller CArchive TOC & entry-script metadata inspector.

Copies the target to %TEMP%/re/pyi_inspect and extracts only script entries
for static marshal/constant inspection. Never executes target code.
"""
import argparse
import hashlib
import marshal
import os
import pathlib
import shutil
import struct
import types
import zlib

MAGIC = b"MEI\x0c\x0b\x0a\x0b\x0e"


def dump_code_summary(co: types.CodeType, indent: int = 0) -> None:
    pad = "  " * indent
    print(f"{pad}code {co.co_name} args={co.co_varnames[:co.co_argcount]} names={co.co_names}")
    consts = [c for c in co.co_consts if not isinstance(c, types.CodeType)]
    print(f"{pad}  consts={consts[:40]}")
    for c in co.co_consts:
        if isinstance(c, types.CodeType):
            dump_code_summary(c, indent + 1)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("target", help="Path to PyInstaller executable")
    args = ap.parse_args()

    src = pathlib.Path(args.target)
    work = pathlib.Path(os.environ.get("TEMP", "/tmp")) / "re" / "pyi_inspect"
    work.mkdir(parents=True, exist_ok=True)
    dst = work / src.name
    shutil.copy2(src, dst)

    raw = dst.read_bytes()
    sha = hashlib.sha256(raw).hexdigest()
    print(f"File: {src.name} size={len(raw)} sha256={sha}")

    idx = raw.rfind(MAGIC)
    if idx == -1:
        print("No PyInstaller MEI cookie found.")
        return

    cookie = raw[idx : idx + 88]
    _, pkg_len, toc_off, toc_len, pyver = struct.unpack("!8sIiIi", cookie[:24])
    pkg_start = idx + 24 - pkg_len
    for clen in (88, 24):
        pstart = idx + clen - pkg_len
        if pstart >= 0 and pstart + toc_off + toc_len <= idx + clen:
            pkg_start = pstart
            break

    print(f"pyver={pyver} pkg_start={pkg_start} toc_off={toc_off} toc_len={toc_len}")
    pos = pkg_start + toc_off
    end = pos + toc_len
    while pos < end:
        elen, dpos, dlen, _ulen, cflag, tcode = struct.unpack("!IIIIBB", raw[pos : pos + 18])
        ename = raw[pos + 18 : pos + elen].split(b"\x00", 1)[0].decode("utf-8", "replace")
        if tcode == ord("s") and not ename.startswith("pyi"):
            chunk = raw[pkg_start + dpos : pkg_start + dpos + dlen]
            if cflag:
                chunk = zlib.decompress(chunk)
            print(f"\n--- script: {ename} ---")
            try:
                co = marshal.loads(chunk)
                dump_code_summary(co)
            except Exception as exc:
                print(f"marshal error (version mismatch?): {exc}")
        pos += elen


if __name__ == "__main__":
    main()
