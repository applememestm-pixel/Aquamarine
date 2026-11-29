"""Device-set chain (§5.1–5.6): operations, signatures and the fold.

`fold(ops)` is a pure function of the SET of valid operations: the order in
which a device learned them never matters (I15, I52, §5.6).
"""
import copy
from dataclasses import dataclass, field

from . import cbor
from .crypto import H, SigningKey, verify_strict
from .events import SignedEvent
from .rules import PENDING_WAIT, REV6, Rules

DSET_DOMAIN = b"aquamarine/dset-op/v1\x00"
KINDS = {"genesis", "add", "revoke", "cosign", "cancel", "confirm", "resolve", "reset"}


@dataclass(frozen=True)
class DsetOp:
    raw: bytes
    sig: bytes
    d: dict = field(compare=False, hash=False)
    head: bytes = field(compare=False, hash=False)

    @staticmethod
    def build(account, seq, prev, op, hlc, by_kind, key: SigningKey) -> "DsetOp":
        d = {"v": 1, "account": account, "seq": seq, "prev": sorted(prev), "op": op,
             "hlc": list(hlc), "by": [by_kind, key.pk]}
        raw = cbor.enc(d)
        sig = key.sign(DSET_DOMAIN, raw)
        return DsetOp(raw, sig, d, H(b"aq-dset-v1", raw, sig))

    @staticmethod
    def parse(raw, sig) -> "DsetOp | None":
        try:
            d = cbor.dec(raw)
        except cbor.CborError:
            return None
        if cbor.enc(d) != raw or not isinstance(d, dict):
            return None
        if set(d) != {"v", "account", "seq", "prev", "op", "hlc", "by"} or d["v"] != 1:
            return None
        if not isinstance(d["op"], dict) or d["op"].get("k") not in KINDS:
            return None
        if not (isinstance(d["by"], list) and len(d["by"]) == 2 and d["by"][0] in ("dev", "rec")):
            return None
        if not verify_strict(d["by"][1], DSET_DOMAIN, raw, sig):
            return None
        return DsetOp(raw, sig, d, H(b"aq-dset-v1", raw, sig))

    @property
    def kind(self):
        return self.d["op"]["k"]

    @property
    def by(self):
        return tuple(self.d["by"])

    @property
    def prev(self):
        return self.d["prev"]


@dataclass
class DState:
    genesis: bool = False
    recovery: bytes | None = None
    active: set = field(default_factory=set)
    trusted: set = field(default_factory=set)
    pending_adds: dict = field(default_factory=dict)
    revoked: dict = field(default_factory=dict)       # pk → (dseq, ehash)
    suspended: set = field(default_factory=set)
    pending: dict = field(default_factory=dict)       # op head → {"by", "X", "cutoff", "hlc"}
    disputes: dict = field(default_factory=dict)      # op head → (X, by)
    confirmed: dict = field(default_factory=dict)     # op head → X
    canceled_by_x: set = field(default_factory=set)   # op heads
    warnings: list = field(default_factory=list)
    lost: list = field(default_factory=list)          # heads of discarded branches (§5.6, Р4)

    def authorized(self, pk) -> bool:
        return pk in self.active and pk not in self.suspended


class Chain:
    """All ops of one account a device knows, plus the fold."""

    def __init__(self, account: bytes, rules: Rules = REV6):
        self.account = account
        self.rules = rules
        self.ops: dict[bytes, DsetOp] = {}
        self.pending_ops: dict[bytes, DsetOp] = {}
        self._memo: dict = {}

    # ---- knowledge ----
    def add(self, op: DsetOp) -> bool:
        if op.d["account"] != self.account or op.head in self.ops:
            return False
        if not all(p in self.ops for p in op.prev):
            self.pending_ops[op.head] = op
            return False
        self.ops[op.head] = op
        self._memo.clear()
        progressed = True
        while progressed:
            progressed = False
            for h, o in list(self.pending_ops.items()):
                if all(p in self.ops for p in o.prev):
                    self.ops[h] = o
                    del self.pending_ops[h]
                    progressed = True
        return True

    def ancestors(self, head: bytes) -> frozenset:
        out, stack = set(), [head]
        while stack:
            h = stack.pop()
            if h in out or h not in self.ops:
                continue
            out.add(h)
            stack.extend(self.ops[h].prev)
        return frozenset(out)

    def tips(self, C=None) -> list:
        C = set(self.ops) if C is None else set(C)
        children = {p for h in C for p in self.ops[h].prev}
        return sorted(h for h in C if h not in children)

    def heads(self) -> list:
        return self.tips()

    def state(self) -> DState:
        return self.fold(frozenset(self.ops))

    def state_at(self, head: bytes) -> DState:
        return self.fold(self.ancestors(head))

    def includes(self, head: bytes, op_head: bytes) -> bool:
        return head in self.ops and op_head in self.ancestors(head)

    # ---- fold ----
    def fold(self, C: frozenset) -> DState:
        if C in self._memo:
            return self._memo[C]
        if not C:
            st = DState()
        else:
            tips = self.tips(C)
            if len(tips) == 1:
                t = tips[0]
                st = copy.deepcopy(self.fold(C - {t}))
                self._apply(st, self.ops[t], C - {t})
            else:
                st = self._fork(C, tips)
        self._memo[C] = st
        return st

    def _fork(self, C, tips) -> DState:
        common = frozenset.intersection(*(self.ancestors(t) for t in tips))
        branches = {t: self.fold(self.ancestors(t)) for t in tips}
        after = {t: self.ancestors(t) - common for t in tips}
        if self.rules.trusted_revocation:
            base = self.fold(common)
            ops = [self.ops[t] for t in tips]
            authors = [o.by[1] for o in ops]
            if (all(after[t] == {t} for t in tips)
                    and all(o.d['op']['k'] == 'add' and o.by[0] == 'dev'
                            and base.authorized(o.by[1])
                            and o.d['seq'] == max((self.ops[p].d['seq'] for p in o.prev), default=0) + 1
                            for o in ops)
                    and len(set(authors)) == len(authors)):
                st = copy.deepcopy(base)
                for o in ops:
                    dev = o.d['op']['dev']
                    if dev not in st.active and dev not in st.revoked:
                        st.pending_adds[o.head] = dev
                return st
        rec_first = {}
        for t in tips:
            recs = [h for h in after[t] if self.ops[h].by[0] == "rec"]
            if recs:
                rec_first[t] = min(recs)
        revoked = {}
        for b in branches.values():
            for pk, cut in b.revoked.items():
                if pk not in revoked or cut[0] < revoked[pk][0]:
                    revoked[pk] = cut
        if rec_first:
            canon = min(rec_first, key=lambda t: rec_first[t])
            st = copy.deepcopy(branches[canon])
            if self.rules.trusted_revocation:
                # Do not reapply revocations from branches discarded by recovery.
                revoked = dict(st.revoked)
            if len(rec_first) > 1:
                st.warnings.append("recovery key used twice")
            st.lost.extend(h for t in tips if t != canon for h in sorted(after[t]))
        else:
            base = copy.deepcopy(self.fold(common))
            st = copy.deepcopy(branches[tips[0]])
            st.active = set.intersection(*(b.active for b in branches.values()))
            st.trusted = set.intersection(*(b.trusted for b in branches.values()))
            st.pending = {}
            for b in branches.values():
                st.pending.update(b.pending)
                st.disputes.update(b.disputes)
                st.suspended |= b.suspended
                st.confirmed.update(b.confirmed)
                st.canceled_by_x |= b.canceled_by_x
            for t in tips:
                for h in after[t]:
                    o = self.ops[h]
                    if o.by[0] == "dev":
                        st.suspended.add(o.by[1])
            # Cancel by X in one branch and Confirm in another (§5.3): dispute, X not revoked.
            for oph in list(st.confirmed):
                if oph in st.canceled_by_x:
                    X = st.confirmed.pop(oph)
                    info = base.pending.get(oph) or {"by": None, "X": X}
                    if X in revoked and not any(X in b.revoked and oph not in b.confirmed for b in branches.values()):
                        del revoked[X]
                    st.active |= {X} & set.union(*(b.active for b in branches.values()), base.active)
                    st.suspended |= {X} | ({info["by"]} if info["by"] else set())
                    st.disputes[oph] = (X, info["by"])
            st.warnings.append("device set fork")
        st.revoked = revoked
        st.active -= set(revoked)
        st.trusted -= set(revoked)
        st.suspended -= set(revoked)
        return st

    def _apply(self, st: DState, o: DsetOp, before: frozenset):
        d, op = o.d, o.d["op"]
        k = op["k"]
        seq_ok = d["seq"] == (max((self.ops[p].d["seq"] for p in o.prev), default=0) + 1)
        by_kind, by_pk = o.by
        if not seq_ok:
            return
        if k == "genesis":
            if st.genesis or o.prev or by_kind != "dev" or by_pk not in op["devices"]:
                return
            st.genesis, st.recovery, st.active = True, op["recovery"], set(op["devices"])
            st.trusted = set(st.active)
            return
        if not st.genesis:
            return
        is_rec = by_kind == "rec" and by_pk == st.recovery
        is_dev = by_kind == "dev" and st.authorized(by_pk)
        if not (is_rec or is_dev):
            if k == "cancel" and by_kind == "dev":
                pass  # X may be suspended later only by its own cancel; checked below
            else:
                return
        if k == "add":
            dev = op["dev"]
            if dev in st.revoked or dev in st.active:
                return
            st.active.add(dev)
            if is_rec:
                st.trusted.add(dev)
        elif k == "revoke":
            X, cut = op["dev"], tuple(op["cutoff"])
            if X not in st.active:
                return
            if is_rec:
                self._close_dispute_for(st, X)
                self._effective(st, X, cut)
                return
            if self.rules.trusted_revocation and by_pk not in st.trusted:
                return
            if X == by_pk:
                return
            other = [h for h, p in st.pending.items() if p["X"] == X and p["by"] != by_pk
                     and p["by"] not in st.suspended]
            if other:  # second request = cosign of the first (§5.3 table)
                c0 = st.pending[other[0]]["cutoff"]
                self._effective(st, X, min(c0, cut, key=lambda c: c[0]))
                return
            if any(p["by"] == by_pk for p in st.pending.values()):
                return
            st.pending[o.head] = {"by": by_pk, "X": X, "cutoff": cut, "hlc": tuple(d["hlc"])}
        elif k == "cosign":
            p = st.pending.get(op["op"])
            if not p or not is_dev or by_pk in (p["by"], p["X"]) or p["by"] in st.suspended:
                return
            if self.rules.trusted_revocation and (by_pk not in st.trusted or p["by"] not in st.trusted):
                return
            self._effective(st, p["X"], p["cutoff"])
        elif k == "cancel":
            p = st.pending.get(op["op"])
            if not p:
                return
            if by_kind == "dev" and by_pk == p["X"] and p["X"] in st.active and p["X"] not in st.suspended:
                del st.pending[op["op"]]
                st.suspended |= {p["X"], p["by"]}
                st.disputes[op["op"]] = (p["X"], p["by"])
                st.canceled_by_x.add(op["op"])
            elif (is_dev and by_pk == p["by"]) or is_rec:
                del st.pending[op["op"]]
        elif k == "confirm":
            p = st.pending.get(op["op"])
            if not p:
                return
            third = is_dev and by_pk not in (p["by"], p["X"])
            own = is_dev and by_pk == p["by"] and self._evidence_ok(op, p, before)
            if self.rules.trusted_revocation:
                third = third and by_pk in st.trusted and p["by"] in st.trusted
                own = False
            if not (third or is_rec or own):
                return
            st.confirmed[op["op"]] = p["X"]
            self._effective(st, p["X"], tuple(op["cutoff"]))
        elif k == "resolve":
            if not is_rec:
                return
            dsp = op["dispute"]
            if dsp in st.disputes:
                for pk in st.disputes.pop(dsp):
                    if pk not in st.revoked:
                        st.suspended.discard(pk)
            if len(o.prev) > 1:  # ends a fork (§5.6)
                st.suspended = {pk for pk in st.suspended if any(pk in v for v in st.disputes.values())}
        elif k == "reset":
            if not is_rec:
                return
            cuts = {c[0]: (c[1], c[2]) for c in op["cutoffs"]}
            for pk in list(st.active):
                if pk not in op["devices"]:
                    self._effective(st, pk, cuts.get(pk, (0, bytes(32))))
            st.active |= {pk for pk in op["devices"] if pk not in st.revoked}
            if self.rules.trusted_revocation:
                st.trusted = set(st.active)
            st.pending.clear()
            st.disputes.clear()
            st.suspended.clear()

    def _close_dispute_for(self, st, X):
        for h, pair in list(st.disputes.items()):
            if X in pair:
                del st.disputes[h]
                for pk in pair:
                    if pk != X:
                        st.suspended.discard(pk)

    @staticmethod
    def _effective(st, X, cut):
        st.revoked[X] = tuple(cut)
        st.active.discard(X)
        st.trusted.discard(X)
        st.suspended.discard(X)
        for h in [h for h, p in st.pending.items() if p["X"] == X or p["by"] == X]:
            del st.pending[h]

    def _evidence_ok(self, op, p, before) -> bool:
        evs = []
        for raw, sig in op.get("evidence", []):
            se = SignedEvent.parse(raw, sig)
            if not se or se.ev["signer"] != p["X"]:
                return False
            # X saw the request: its dset head has the request among its ancestors.
            if se.ev["dset"] not in self.ops or op["op"] not in self.ancestors(se.ev["dset"]):
                return False
            evs.append(se)
        if not evs:
            return False
        if self.rules.confirm_evidence == "rev6":
            return any(e.ev["hlc"][0] >= p["hlc"][0] + PENDING_WAIT for e in evs)
        ts = sorted(e.ev["hlc"][0] for e in evs)
        return ts[-1] - ts[0] >= PENDING_WAIT


def genesis_op(account, dev_key: SigningKey, devices, recovery_pk, hlc=(0, 0)):
    return DsetOp.build(account, 1, [], {"k": "genesis", "devices": sorted(devices), "recovery": recovery_pk},
                        hlc, "dev", dev_key)


def next_op(chain: Chain, op: dict, key: SigningKey, kind="dev", hlc=(0, 0), prev=None):
    prev = chain.heads() if prev is None else prev
    seq = max((chain.ops[p].d["seq"] for p in prev), default=0) + 1
    return DsetOp.build(chain.account, seq, prev, op, hlc, kind, key)
