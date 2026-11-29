"""Old clients (§11): history pages `hist/…` written by my old devices and the
legacy `mid` derivation (§11.1, §11.3)."""
from .crypto import H
from .events import ZERO32


def legacy_mid(conv, author, at, text, k):
    return H(b"aq-legacy-mid-v1", conv, author, at.to_bytes(8, "big"), text.encode(), k.to_bytes(4, "big"))[:16]


def write_hist(world, account, conv, row):
    """An old device appends a row to the server pages. row: author, at, text[, edit_of]."""
    world.hist.setdefault((account, conv), []).append(dict(row, writer="old"))


def assign_mids(conv, server_rows, local_rows):
    """§11.1: k counts over the server pages first, then over local-only rows."""
    seen, out = {}, []
    def key(r):
        return (r["author"], r["at"], r["text"])
    server_keys = [key(r) for r in server_rows if "edit_of" not in r]
    for r in server_rows:
        if "edit_of" in r:
            continue
        k = seen.get(key(r), 0)
        seen[key(r)] = k + 1
        out.append((legacy_mid(conv, r["author"], r["at"], r["text"], k), r))
    remaining = list(server_keys)
    for r in local_rows:
        if "edit_of" in r:
            continue
        if key(r) in remaining:
            remaining.remove(key(r))        # already counted from the server
            continue
        k = seen.get(key(r), 0)
        seen[key(r)] = k + 1
        out.append((legacy_mid(conv, r["author"], r["at"], r["text"], k), r))
    return out


def import_hist(dev, conv, local_rows=()):
    """New client reads hist/… (§11.3). Only additions; never deletion by absence;
    an edit only of a message whose visible version itself came from hist/…"""
    rows = [r for r in dev.w.hist.get((dev.account, conv), []) if r.get("writer") == "old"]
    c = dev.convs[conv]
    known = {e.op["mid"] for e in c.events.values() if "mid" in e.op}
    done = []
    for mid, r in assign_mids(conv, rows, list(local_rows)):
        if mid in known or mid in c.c_deleted or mid in c.c_hidden:
            continue
        dev.emit(conv, {"k": "legacy", "mid": mid, "author": r["author"], "at": r["at"], "content": r["text"]})
        known.add(mid)
        done.append(mid)
    for r in rows:
        if "edit_of" not in r:
            continue
        a, at, old = r["edit_of"]
        mid = legacy_mid(conv, a, at, old, 0)
        cr, heads = dev._versions(c, mid)
        if cr is None or cr.op["k"] != "legacy" or a != dev.account:
            continue                       # never over a signed Create or someone else's
        if any(h.op["k"] == "edit" for h in heads):
            continue                       # visible version is a signed Edit: not overwritten
        dev.emit(conv, {"k": "edit", "mid": mid, "deps": sorted(h.ev["eid"] for h in heads), "content": r["text"]})
    return done
