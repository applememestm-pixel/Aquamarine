"""Reference fold: the state a conversation MUST have, computed directly from the
set of all valid events (global knowledge), with none of the replica's
machinery (no streams, pending, quarantine, compaction, snapshots).

Written separately from the replica on purpose: tests compare the two.
"""
from .crypto import H
from .events import LEGACY_DEV, order_key


def mid_binding_ok(op) -> bool:
    return op.get("mid") == H(b"aq-mid-v1", op["author"], op.get("nonce", b""))[:16]


class Universe:
    """Everything that happened: all signed events, all device-set chains,
    conversations and their participants. Built by the simulator."""

    def __init__(self):
        self.events = {}          # ehash → SignedEvent
        self.chains = {}          # account → dset.Chain with every op
        self.convs = {}           # conv → {"members": set(uid), "group": bool}
        self.session = {}         # conv → list of legacy unsigned frames (§11.2)
        self.boundary = {}        # device pk → dseq kept irreversibly (floor), set by tests

    def account_of(self, pk):
        for acc, ch in self.chains.items():
            st = ch.state()
            if pk in st.active or pk in st.revoked:
                return acc
        return None


def signer_valid(U: Universe, se) -> bool:
    """§6 step 4 with global knowledge, §5.4 chain rule."""
    acc = se.ev["actor"]
    ch = U.chains.get(acc)
    if ch is None:
        return False
    st = ch.state()
    pk = se.ev["signer"]
    if pk in st.active:
        return True
    if pk not in st.revoked:
        return False
    cut_dseq, cut_eh = st.revoked[pk]
    keep = U.boundary.get(pk, 0)
    if se.ev["dseq"] <= keep:
        return _on_chain(U, pk, se, keep_any=True)
    if se.ev["dseq"] > cut_dseq:
        return False
    return _on_chain(U, pk, se, tip=cut_eh)


def _on_chain(U, pk, se, tip=None, keep_any=False):
    log = {e.ehash: e for e in U.events.values() if e.ev["signer"] == pk}
    if keep_any and tip is None:
        return True
    h = tip
    while h in log:
        if h == se.ehash:
            return True
        h = log[h].ev["prev"]
    return False


def view(U: Universe, conv: bytes, me: bytes, rules) -> dict:
    """Conversation as account `me` must see it."""
    info = U.convs[conv]
    members, group = info["members"], info["group"]
    evs = [e for e in U.events.values() if e.is_conv and e.body["conv"] == conv and signer_valid(U, e)]
    # Own events are visible only to their account.
    evs = [e for e in evs if e.body["aud"] == "S" or e.ev["actor"] == me]
    evs = [e for e in evs if e.ev["actor"] in members]

    rosters = _rosters(evs, info)

    def admin(e, role_set):
        if not group:
            return False
        r = rosters.get(e.op.get("roster"))
        if r is None or r.ev["actor"] is None:
            return False
        role = dict((m[0], m[1]) for m in r.op["members"]).get(e.ev["actor"])
        if role not in role_set:
            return False
        for r2 in rosters.values():
            if r2.op["version"] > r.op["version"] and _descends(rosters, r2, r):
                role2 = dict((m[0], m[1]) for m in r2.op["members"]).get(e.ev["actor"])
                if role2 not in role_set:
                    cut = dict((c[0], c[1]) for c in r2.op["cut"]).get(e.ev["signer"], 0)
                    if cut < e.body["cseq"]:
                        return False
        return True

    # 1. epoch
    epoch = 0
    for e in evs:
        o = e.op
        if o["k"] == "deleteconv" and o["to"] == o["from"] + 1 and e.body["epoch"] == o["from"]:
            if (not group) or admin(e, {"owner"}):
                epoch = max(epoch, o["to"])
    cur = [e for e in evs if e.body["epoch"] == epoch]

    # 2. messages
    creates = {}
    for e in sorted(cur, key=lambda x: x.ehash):
        o = e.op
        if o["k"] == "create":
            if e.ev["actor"] != o["author"]:
                continue
            if rules.mid_binding and not mid_binding_ok(o):
                continue
            if o["mid"] in creates and creates[o["mid"]].op["author"] != o["author"]:
                if rules.mid_binding:
                    continue
            creates.setdefault(o["mid"], e)
        elif o["k"] == "legacy" and e.ev["actor"] == me:
            creates.setdefault(o["mid"], e)
    deleted, hidden, clear = set(), set(), None
    for e in cur:
        o = e.op
        if o["k"] == "delete":
            c = creates.get(o["mid"])
            if o["scope"] == "E":
                if c is not None and (e.ev["actor"] == c.op["author"] or admin(e, {"owner", "admin"})):
                    deleted.add(o["mid"])
            elif e.ev["actor"] == me:
                hidden.add(o["mid"])
        elif o["k"] == "clearme" and e.ev["actor"] == me:
            k = tuple(o["upto"])
            clear = k if clear is None or k > clear else clear

    msgs = []
    for mid, c in creates.items():
        key = order_key(c)
        if mid in deleted or mid in hidden or (clear is not None and key <= clear):
            continue
        author = c.op["author"]
        versions = {c.ev["eid"]: (c, [])}
        for e in cur:
            o = e.op
            if o["k"] == "edit" and o["mid"] == mid and e.ev["actor"] == author:
                versions[e.ev["eid"]] = (e, o["deps"])
        covered = {d for _, deps in versions.values() for d in deps}
        heads = [v for eid, (v, _) in versions.items() if eid not in covered]
        top = max(heads, key=lambda v: (v.ev["hlc"][0], v.ev["hlc"][1], v.ev["log"], v.ev["eid"]))
        content = top.op["content"]
        # reactions
        adds, rems = {}, set()
        for e in cur:
            o = e.op
            if o["k"] == "react" and o["mid"] == mid and o["add"]:
                adds.setdefault((e.ev["actor"], o["emoji"]), set()).add(e.ev["eid"])
        tag_owner = {t: x for x, ts in adds.items() for t in ts}
        for e in cur:
            o = e.op
            if o["k"] == "react" and o["mid"] == mid and not o["add"]:
                x = (e.ev["actor"], o["emoji"])
                if o["tags"] and all(tag_owner.get(t) == x for t in o["tags"]):
                    rems |= set(o["tags"])
        counts = {}
        for (reactor, emoji), ts in adds.items():
            if ts - rems:
                counts[emoji] = counts.get(emoji, 0) + 1
        msgs.append((key, mid, author, content, len(heads) > 1, tuple(sorted(counts.items())),
                     c.op.get("reply_to")))
    msgs.sort()

    last_key = msgs[-1][0] if msgs else None
    all_keys = [order_key(c) for c in creates.values()]
    max_key = max(all_keys) if all_keys else None
    reads, delivers = {}, {}
    for e in cur:
        o = e.op
        if o["k"] in ("read", "deliver"):
            d = reads if o["k"] == "read" else delivers
            k = tuple(o["upto"])
            if max_key is not None and k > max_key:
                k = max_key
            if max_key is None:
                continue
            a = e.ev["actor"]
            if a not in d or k > d[a]:
                d[a] = k
    return {"epoch": epoch, "messages": msgs, "reads": dict(sorted(reads.items())),
            "delivers": dict(sorted(delivers.items())), "last": last_key}


def _rosters(evs, info):
    out = {}
    for e in evs:
        if e.op["k"] == "roster":
            out[e.ehash] = e
    # validity: chain from a genesis roster (prev = 0) signed by the owner; each next by an admin of prev
    valid = {}
    changed = True
    while changed:
        changed = False
        for h, r in out.items():
            if h in valid:
                continue
            o = r.op
            if o["prev"] == bytes(32):
                if o["version"] == 1 and r.ev["actor"] == o["owner"] == info.get("owner"):
                    valid[h] = r
                    changed = True
            elif o["prev"] in valid:
                p = valid[o["prev"]]
                roles = dict((m[0], m[1]) for m in p.op["members"])
                if (o["version"] == p.op["version"] + 1 and roles.get(r.ev["actor"]) in ("owner", "admin")
                        and (o["owner"] == p.op["owner"] or r.ev["actor"] == p.op["owner"])):
                    valid[h] = r
                    changed = True
    return valid


def _descends(rosters, r2, r):
    h = r2.op["prev"]
    while h in rosters:
        if h == r.ehash:
            return True
        h = rosters[h].op["prev"]
    return False
