#!/usr/bin/env python3
"""Verify the licensed, byte-for-byte upstream GLib source and exact fixed file."""
import hashlib
from pathlib import Path
import tomllib

root = Path(__file__).resolve().parent.parent
vendor = root / "vendor"
src = vendor / "glib-0.18.5"
manifest = vendor / "glib-0.18.5.upstream.sha256"
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
assert sha(manifest) == "c977877cf8a028d8e42fc2ce60cd85ae193c8959147d5560ed1958b9bfba6875"
entries = {}
for line in manifest.read_text().splitlines():
    digest, path = line.split("  ", 1)
    assert path not in entries
    entries[path] = digest
assert len(entries) == 121
assert set(entries) == {p.relative_to(src).as_posix() for p in src.rglob("*") if p.is_file()}
entries["src/variant_iter.rs"] = "a0f5ee8acb8faa089bcdfbc9a57372609fce7654026ccef7d9a224d05a654ccc"
for path, digest in entries.items():
    assert sha(src / path) == digest, path
for c in ("aqua-client-ui", "aqua-server-app"):
    p = root / "crates" / c
    cfg = tomllib.loads((p / "Cargo.toml").read_text())
    assert cfg["patch"]["crates-io"]["glib"]["path"] == "../../vendor/glib-0.18.5"
    lock = tomllib.loads((p / "Cargo.lock").read_text())
    glib = [x for x in lock["package"] if x["name"] == "glib"]
    assert len(glib) == 1 and glib[0]["version"] == "0.18.5" and "source" not in glib[0]
print("GLib upstream archive and exact RUSTSEC-2024-0429 backport verified (121 files).")
