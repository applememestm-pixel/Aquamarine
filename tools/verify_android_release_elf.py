#!/usr/bin/env python3
"""Fail closed on missing or non-16-KiB-aligned ARM64 native APK libraries."""
import struct
import sys
import zipfile


def check(data, name):
    if len(data) < 64 or data[:6] != b"\x7fELF\x02\x01":
        raise ValueError(f"{name}: expected little-endian ELF64")
    if struct.unpack_from("<H", data, 18)[0] != 183:
        raise ValueError(f"{name}: expected AArch64")
    off, = struct.unpack_from("<Q", data, 32)
    size, count = struct.unpack_from("<HH", data, 54)
    if size < 56 or not count or off + size * count > len(data):
        raise ValueError(f"{name}: invalid program header table")
    loads = 0
    for i in range(count):
        kind, _, poff, vaddr, _, filesz, memsz, align = struct.unpack_from("<II6Q", data, off + i * size)
        if kind != 1:
            continue
        loads += 1
        if align < 16384 or align & (align - 1) or (poff - vaddr) % 16384 or poff + filesz > len(data) or memsz < filesz:
            raise ValueError(f"{name}: invalid/unaligned PT_LOAD (alignment {align})")
    if not loads:
        raise ValueError(f"{name}: missing PT_LOAD")
    print(f"{name}: {loads} PT_LOAD segments aligned")


with zipfile.ZipFile(sys.argv[1]) as apk:
    names = [n for n in apk.namelist() if n.startswith("lib/arm64-v8a/") and n.endswith(".so")]
    if not names or len(names) != len(set(names)):
        raise ValueError("missing or duplicate ARM64 libraries")
    for name in names:
        check(apk.read(name), name)
