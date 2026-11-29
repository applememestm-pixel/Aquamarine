"""Simulated network and relay.

Network: messages wait in a pool; the scheduler delivers them in random
order, duplicates some, holds back those on cut links until the link heals.
Nothing is lost for good: a dropped send is the same as a later resend from
the outbox (§7.4).

Relay: stores encrypted log segments, originals, snapshots and device-set
chains. It can be told to misbehave: hide a log tail, roll a log back, serve
a tampered segment (§10).
"""
import random

from . import cbor
from .crypto import open_sealed, seal


class Network:
    def __init__(self, rng: random.Random, dup=0.1):
        self.rng = rng
        self.pool = []           # (src, dst, msg)
        self.devices = {}        # name → device
        self.cut = set()         # frozenset({a, b}) or ("down", name)
        self.dup = dup
        self.delivered = 0

    def register(self, dev):
        self.devices[dev.name] = dev

    def send(self, src, dst, msg):
        if dst in self.devices:
            self.pool.append((src, dst, msg))

    def blocked(self, src, dst):
        return frozenset((src, dst)) in self.cut or ("down", dst) in self.cut or ("down", src) in self.cut

    def step(self) -> bool:
        ready = [i for i, (s, d, _) in enumerate(self.pool) if not self.blocked(s, d)]
        if not ready:
            return False
        i = self.rng.choice(ready)
        src, dst, msg = self.pool[i]
        if self.rng.random() >= self.dup:
            self.pool.pop(i)
        self.delivered += 1
        self.devices[dst].receive(src, msg)
        return True

    def run(self, limit=200000):
        n = 0
        while self.step():
            n += 1
            if n > limit:
                raise RuntimeError("network did not settle")
        return n


class Relay:
    def __init__(self, history_key: bytes):
        self.k = history_key
        self.segments = {}       # log → {first: (first, last, last_ehash, blob)}
        self.originals = {}      # ehash → blob
        self.by_stream = {}      # (signer, conv, aud) → {cseq: ehash}
        self.snapshots = {}      # hash → (checkpoint wire, blob)
        self.chains = {}         # account → {head: (raw, sig)}
        self.hist_pages = {}     # conv → list of legacy page rows (§11.3)
        self.hide_after = {}     # log → dseq: serve nothing beyond (§10)
        self.tamper = set()      # logs whose next served segment gets a flipped byte
        self.now_skew = 0

    # --- segments (§6: AAD binds log and range) ---
    @staticmethod
    def seg_aad(log, first, last, last_eh):
        return b"aq-seg-v1" + log + first.to_bytes(8, "big") + last.to_bytes(8, "big") + last_eh

    def put_segment(self, log, entries):
        first, last = entries[0].ev["dseq"], entries[-1].ev["dseq"]
        last_eh = entries[-1].ehash
        blob = seal(self.k, self.seg_aad(log, first, last, last_eh), cbor.enc([[e.raw, e.sig] for e in entries]))
        self.segments.setdefault(log, {})[first] = (first, last, last_eh, blob)

    def get_segments(self, log, after: int):
        out = []
        for first, (f, l, eh, blob) in sorted(self.segments.get(log, {}).items()):
            if l <= after:
                continue
            if log in self.hide_after and f > self.hide_after[log]:
                break
            if log in self.tamper:
                blob = blob[:-1] + bytes([blob[-1] ^ 1])
            out.append((f, l, eh, blob))
        return out

    def head(self, log):
        segs = [s for s in self.segments.get(log, {}).values()
                if not (log in self.hide_after and s[0] > self.hide_after[log])]
        return max((s[1] for s in segs), default=0)

    def delete_upto(self, log, dseq):
        for first in [f for f, s in self.segments.get(log, {}).items() if s[1] <= dseq]:
            del self.segments[log][first]

    # --- originals of peer events referenced by receipts (§7.1) ---
    def put_original(self, se):
        self.originals[se.ehash] = seal(self.k, b"aq-orig-v1" + se.ehash, cbor.enc([se.raw, se.sig]))
        if se.is_conv:
            self.by_stream.setdefault(se.stream, {})[se.body["cseq"]] = se.ehash

    def get_original(self, ehash):
        blob = self.originals.get(ehash)
        if blob is None:
            return None
        pt = open_sealed(self.k, b"aq-orig-v1" + ehash, blob)
        return None if pt is None else cbor.dec(pt)

    def stream_originals(self, sid, lo, hi):
        m = self.by_stream.get(sid, {})
        return [self.get_original(m[c]) for c in range(lo, hi + 1) if c in m]

    # --- device-set chains ---
    def put_op(self, op):
        self.chains.setdefault(op.d["account"], {})[op.head] = (op.raw, op.sig)

    def get_ops(self, account):
        return list(self.chains.get(account, {}).values())

    # --- snapshots (§8.3) ---
    def put_snapshot(self, h, checkpoint_wire, blob):
        self.snapshots[h] = (checkpoint_wire, blob)
