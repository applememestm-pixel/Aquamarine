"""A replica: one device running the protocol of revision 6.

Everything a device knows it learned from messages it received or from the
relay. It never reads the Universe (that is the test oracle's knowledge).
"""
import copy
import os

from . import cbor
from .crypto import H, SigningKey, dev_ref, open_sealed, rand16, verify_strict
from .dset import Chain, DsetOp, next_op
from .events import ZERO32, SignedEvent, order_key
from .rules import COMPACT_AGE, DRIFT, Q_MAX, REV6, SUSPECT

NOTICE_DOMAIN = b"aquamarine/revoke-notice/v1\x00"
ATTEST_DOMAIN = b"aquamarine/heads-attest/v1\x00"
CKPT_DOMAIN = b"aquamarine/stream-ckpt/v1\x00"


class ConvNotVerified(Exception):
    pass


class Conv:
    def __init__(self, conv, members, group, owner):
        self.id, self.members, self.group, self.owner = conv, set(members), group, owner
        self.events = {}                 # ehash → SignedEvent (retained)
        self.c_epoch = 0                 # epoch fixed by a compacted DeleteConv
        self.c_deleted = set()           # compacted Delete{Everyone} (current epoch)
        self.c_hidden = set()
        self.c_R = set()                 # removed OR-Set tags, forever (§4.1)
        self.del_by = {}                 # compacted mid → (signer pk, aud): who deleted it
        self.tag_by = {}                 # removed tag → actor (reactor account)
        self.c_covered = set()           # eids of versions replaced by a dropped edit (finding F7)
        self.verify = "Verified"         # Verified | Unverified | ServerOnly
        self.first_seen = {}             # ehash → local ms
        self.dropped_old = 0             # old-epoch events dropped on arrival (rev6)


class Device:
    def __init__(self, world, name, account, key: SigningKey, rules=REV6, ev1=True):
        self.w, self.name, self.account, self.key, self.rules, self.ev1 = world, name, account, key, rules, ev1
        self.pk = key.pk
        self.log = dev_ref(self.pk)
        self.skew = 0
        self.chains: dict[bytes, Chain] = {}
        self.convs: dict[bytes, Conv] = {}
        # own log
        self.dseq, self.last_eh, self.hlc = 0, ZERO32, (0, 0)
        self.out_streams = {}            # (conv, aud) → (cseq, ehash)
        # my account's logs (algorithm L)
        self.log_store = {}              # log → {dseq: SignedEvent}
        self.applied = {}                # log → (dseq, ehash)
        self.pend_L = {}                 # log → {dseq: SignedEvent}
        self.frozen = set()              # logs or streams frozen by equivocation (§7.3)
        # streams (algorithm S)
        self.streams = {}                # sid → {"start", "have": (cseq, eh), "pending": {cseq: se}}
        self.stream_cut = {}             # sid → (cseq, ehash) from RevokeNotice
        # quarantine (§3.3)
        self.Q = {}                      # log → [SignedEvent]
        self.paused = set()
        self.alerts = []
        # replication bookkeeping
        self.acks = {}                   # replica pk → heads {log: (dseq, eh)}
        self.ckpts = {}                  # replica pk → (dset head, compacted {log: (dseq, eh)})
        self.full_at = {}                # (log, dseq) → ms
        self.carrier = {}                # ehash of conv event → (log, dseq) of the entry that carries it
        self.receipts = set()            # refs already receipted by any of my devices
        self.compacted = {}              # log → (dseq, eh) this device compacted
        self.known_head = {}             # log → highest dseq seen anywhere
        self.outbox = []
        self.undone = set()              # revoke ops whose undo has been applied

    # ------------------------------------------------------------------ time
    def now(self):
        return self.w.T + self.skew

    def server_now(self):
        return self.w.T + self.w.server_skew

    def _tick_hlc(self):
        t_last, c_last = self.hlc
        t = max(t_last, self.now())
        c = c_last + 1 if t == t_last else 0
        if c > 65535:
            t, c = t + 1, 0
        self.hlc = (t, c)
        return self.hlc

    def _merge_hlc(self, e):
        t_last, c_last = self.hlc
        et, ec = e
        t = max(t_last, et, self.now())
        if t == t_last == et:
            c = max(c_last, ec) + 1
        elif t == t_last:
            c = c_last + 1
        elif t == et:
            c = ec + 1
        else:
            c = 0
        if c > 65535:
            t, c = t + 1, 0
        self.hlc = (t, c)

    # ------------------------------------------------------------------ chains
    def chain(self, acc) -> Chain:
        if acc not in self.chains:
            self.chains[acc] = Chain(acc, self.rules)
            self.refresh_chain(acc)
        return self.chains[acc]

    def refresh_chain(self, acc):
        ch = self.chains.setdefault(acc, Chain(acc, self.rules))
        before = ch.state()
        for raw, sig in self.w.directory.get_ops(acc):
            op = DsetOp.parse(raw, sig)
            if op:
                ch.add(op)
        if ch.state() != before:
            self._on_chain_change(acc)

    def my_chain(self):
        return self.chain(self.account)

    def account_devices(self, acc):
        st = self.chain(acc).state()
        return sorted(st.active)

    def _account_of(self, pk):
        for acc, ch in self.chains.items():
            st = ch.state()
            if pk in st.active or pk in st.revoked:
                return acc
        return None

    def replicas(self):
        return [pk for pk in self.my_chain().state().active]

    def submit_op(self, op: DsetOp):
        self.w.directory.put_op(op)
        self.w.universe_add_op(op)
        self.refresh_chain(op.d["account"])
        for name, dev in self.w.devices.items():
            if dev is not self:
                self.w.net.send(self.name, name, ("op", op.d["account"]))

    # ------------------------------------------------------------------ creating events
    def _entry(self, body):
        if getattr(self, "recovering", False):
            raise RuntimeError("writing before own head is known (§7.3)")
        hlc = self._tick_hlc()
        heads = self.my_chain().heads()
        ev = {"v": 1, "eid": rand16(), "actor": self.account, "signer": self.pk, "log": self.log,
              "dseq": self.dseq + 1, "prev": self.last_eh, "dset": heads[0] if heads else ZERO32,
              "hlc": list(hlc), "body": body}
        se = SignedEvent.build(ev, self.key)
        self.dseq, self.last_eh = se.ev["dseq"], se.ehash
        self.w.universe_add(se)
        self.log_store.setdefault(self.log, {})[se.ev["dseq"]] = se
        self.applied[self.log] = (se.ev["dseq"], se.ehash)
        self.known_head[self.log] = se.ev["dseq"]
        self.w.relay(self.account).put_segment(self.log, [se])
        return se

    def emit(self, conv, op, aud=None):
        c = self.convs[conv]
        if c.verify == "Unverified":
            raise ConvNotVerified(conv)
        if aud is None:
            aud = "O" if op["k"] in ("clearme", "legacy") or (op["k"] == "delete" and op["scope"] == "M") else "S"
        cseq, cprev = self.out_streams.get((conv, aud), (0, ZERO32))
        body = {"t": "conv", "conv": conv, "epoch": self._epoch(c), "aud": aud, "cseq": cseq + 1,
                "cprev": cprev, "op": op}
        se = self._entry(body)
        self.out_streams[(conv, aud)] = (cseq + 1, se.ehash)
        st = self.streams.setdefault(se.stream, {"start": 1, "have": (0, ZERO32), "pending": {}})
        st["have"] = (cseq + 1, se.ehash)
        self._store(c, se, carrier=(self.log, se.ev["dseq"]))
        self._broadcast(se, c)
        return se

    def emit_acct(self, op):
        se = self._entry({"t": "acct", "op": op})
        for pk in self.account_devices(self.account):
            if pk != self.pk:
                self.w.net.send(self.name, self.w.name_of(pk), ("ev", se.raw, se.sig))
        return se

    def _broadcast(self, se, c):
        targets = set()
        if se.body["aud"] == "S":
            for acc in c.members:
                targets |= set(self.account_devices(acc))
        else:
            targets |= set(self.account_devices(self.account))
        for pk in targets - {self.pk}:
            dev = self.w.dev_by_pk.get(pk)
            if dev is None:
                continue
            if dev.ev1:
                self.w.net.send(self.name, dev.name, ("ev", se.raw, se.sig))
            else:
                self.w.net.send(self.name, dev.name, ("legacy", self.w.legacy_frame(se)))

    # convenience ops
    def send_text(self, conv, text, reply_to=None, ttl=None):
        nonce = rand16()
        mid = H(b"aq-mid-v1", self.account, nonce)[:16] if self.rules.mid_binding else rand16()
        return self.emit(conv, {"k": "create", "mid": mid, "nonce": nonce, "author": self.account,
                                "content": text, "reply_to": reply_to, "ttl": ttl})

    def edit(self, conv, mid, text):
        c = self.convs[conv]
        heads = [v.ev["eid"] for v in self._versions(c, mid)[1]]
        return self.emit(conv, {"k": "edit", "mid": mid, "deps": sorted(heads), "content": text})

    def delete(self, conv, mid, scope="E", roster=None):
        return self.emit(conv, {"k": "delete", "mid": mid, "scope": scope, "roster": roster})

    def react(self, conv, mid, emoji, add=True):
        tags = []
        if not add:
            c = self.convs[conv]
            tags = sorted(e.ev["eid"] for e in c.events.values()
                          if e.op["k"] == "react" and e.op["add"] and e.op["mid"] == mid
                          and e.op["emoji"] == emoji and e.ev["actor"] == self.account)
        return self.emit(conv, {"k": "react", "mid": mid, "emoji": emoji, "add": add, "tags": tags})

    def read_upto(self, conv, key=None, kind="read"):
        v = self.view(conv)
        key = key or (v["last"] or (0, 0, bytes(16), bytes(16)))
        return self.emit(conv, {"k": kind, "upto": list(key)})

    def delete_conv(self, conv, roster=None):
        e = self._epoch(self.convs[conv])
        return self.emit(conv, {"k": "deleteconv", "from": e, "to": e + 1, "roster": roster})

    def clear_for_me(self, conv):
        v = self.view(conv)
        return self.emit(conv, {"k": "clearme", "upto": list(v["last"] or (0, 0, bytes(16), bytes(16)))})

    def ack(self):
        heads = {log: [d, eh] for log, (d, eh) in self.applied.items()}
        se = self.emit_acct({"k": "ack", "heads": heads})
        self._update_full()
        return se

    # ------------------------------------------------------------------ receiving
    def receive(self, src, msg):
        kind = msg[0]
        if not self.ev1 and kind != "legacy":
            return                                   # an old client does not run this protocol
        if kind == "ev":
            se = SignedEvent.parse(msg[1], msg[2])
            if se is None:
                self.alerts.append(("bad event", src))
                return
            self._on_event(se, ("dev", src))
        elif kind == "op":
            self.refresh_chain(msg[1])
        elif kind == "notice":
            self._on_notice(msg[1], msg[2])
        elif kind == "sckpt":
            self._on_stream_checkpoint(msg[1], msg[2])
        elif kind == "streq":
            _, sid, lo, hi, reply = msg
            self._streq_reply = reply
            for se in self._serve_stream(sid, lo, hi):
                self.w.net.send(self.name, reply, ("ev", se.raw, se.sig))
        elif kind == "attest_req":
            _, nonce, convs, reply = msg
            self.w.net.send(self.name, reply, ("attest",) + self._attest(nonce, convs))
        elif kind == "attest":
            self.w.attest_box.setdefault(self.name, []).append(msg[1:])
        elif kind == "legacy":
            self.w.legacy_receive(self, src, msg[1])

    def _source_ok(self, se, via) -> bool:
        """§6 step 8: who may forward what."""
        actor = se.ev["actor"]
        if via[0] == "relay":
            return actor == self.account or se.is_conv  # originals behind my receipts
        src_dev = self.w.devices.get(via[1])
        src_acc = src_dev.account if src_dev else None
        if not se.is_conv or se.body["aud"] == "O":
            return actor == self.account and src_acc == self.account
        c = self.convs.get(se.body["conv"])
        return c is not None and src_acc in c.members

    def _on_event(self, se, via):
        if self.chain(se.ev["actor"]).state().genesis is False:
            self.refresh_chain(se.ev["actor"])
        if not self._source_ok(se, via):
            self.alerts.append(("forward refused", se.ehash.hex()[:8]))
            return
        if se.is_conv:
            c = self.convs.get(se.body["conv"])
            if c is None or se.ev["actor"] not in c.members:
                return
        ch = self.chain(se.ev["actor"])
        if se.ev["dset"] != ZERO32 and se.ev["dset"] not in ch.ops:
            self.refresh_chain(se.ev["actor"])
        if not self._signer_ok(se):
            return
        self.known_head[se.ev["log"]] = max(self.known_head.get(se.ev["log"], 0), se.ev["dseq"])
        if se.ev["hlc"][0] > self.now() + DRIFT or self.Q.get(se.ev["log"]):
            q = self.Q.setdefault(se.ev["log"], [])
            if len(q) >= Q_MAX:
                self.paused.add(se.ev["log"])
                return  # not stored, not acked: fetched again later (§3.3)
            if all(x.ehash != se.ehash for x in q):
                q.append(se)
                q.sort(key=lambda x: x.ev["dseq"])
            if se.ev["hlc"][0] > self.now() + SUSPECT:
                self.alerts.append(("suspect clock", se.ev["signer"].hex()[:8]))
            return
        self._admit(se)

    def tick(self):
        for log, q in list(self.Q.items()):
            while q and q[0].ev["hlc"][0] <= self.now() + DRIFT:
                self._admit(q.pop(0))
            if not q:
                del self.Q[log]
                self.paused.discard(log)

    def _signer_ok(self, se) -> bool:
        st = self.chain(se.ev["actor"]).state()
        pk = se.ev["signer"]
        if pk in st.active:
            return True
        if pk in st.revoked:
            cut = st.revoked[pk]
            if se.ev["dseq"] > max(cut[0], self._undo_floor(pk)):
                return False
            if se.is_conv:
                sc = self.stream_cut.get(se.stream)
                if sc and se.body["cseq"] > sc[0]:
                    return False
            return True
        return False

    # ------------------------------------------------------------------ algorithm L / S
    def _admit(self, se):
        if se.ev["actor"] == self.account:
            self._L(se)
        elif se.is_conv:
            self._S(se)

    def _L(self, se):
        log, d = se.ev["log"], se.ev["dseq"]
        if log in self.frozen:
            return
        have = self.applied.get(log, (0, ZERO32))
        store = self.log_store.setdefault(log, {})
        if d <= have[0]:
            if store.get(d) is not None and store[d].ehash != se.ehash:
                self._equivocation(log, se)
            return
        if d == have[0] + 1:
            if se.ev["prev"] != have[1]:
                if store.get(d) is None:
                    self._equivocation(log, se)
                return
            store[d] = se
            self.applied[log] = (d, se.ehash)
            self._on_own_account_entry(se)
            nxt = self.pend_L.get(log, {}).pop(d + 1, None)
            if nxt is not None:
                self._L(nxt)
            return
        p = self.pend_L.setdefault(log, {})
        if d in p and p[d].ehash != se.ehash:
            self._equivocation(log, se)
            return
        p[d] = se

    def _on_own_account_entry(self, se):
        self._merge_hlc(tuple(se.ev["hlc"]))
        if se.is_conv:
            self._S(se, carrier=(se.ev["log"], se.ev["dseq"]))
            return
        op = se.op
        k = op["k"]
        if k == "receipt":
            sid, cseq, dseq, eh = op["of"]
            self.receipts.add(eh)
            orig = self.w.relay(self.account).get_original(eh)
            if orig is not None:
                o = SignedEvent.parse(orig[0], orig[1])
                if o is not None and o.ehash == eh:
                    self._on_event(o, ("relay",))
                    c = self.convs.get(o.body["conv"])
                    if c and o.ehash in c.events and o.ehash not in self.carrier:
                        self.carrier[o.ehash] = (se.ev["log"], se.ev["dseq"])
        elif k == "ack":
            self.acks[se.ev["signer"]] = {lg: tuple(x) for lg, x in op["heads"].items()}
            for lg, (dd, _) in op["heads"].items():
                self.known_head[lg] = max(self.known_head.get(lg, 0), dd)
            self._update_full()
        elif k == "checkpoint":
            self.ckpts[se.ev["signer"]] = (se.ev["dset"], {lg: tuple(x) for lg, x in op["compacted"].items()})
            for lg, (dd, _) in op["heads"].items():
                self.known_head[lg] = max(self.known_head.get(lg, 0), dd)
            self._try_undo()

    def _S(self, se, carrier=None):
        sid = se.stream
        if sid in self.frozen:
            return
        c = self.convs.get(se.body["conv"])
        if c is None:
            return
        st = self.streams.setdefault(sid, {"start": None, "have": (0, ZERO32), "pending": {}})
        cseq = se.body["cseq"]
        if st["start"] is None and cseq == 1:
            st["start"] = 1
        if st["start"] is not None and cseq < st["start"]:
            return
        have = st["have"]
        if cseq <= have[0]:
            known = st.setdefault("seen", {}).get(cseq)
            if known is not None and known != se.ehash:
                self._equivocation(sid, se)
            return
        if cseq == have[0] + 1 and st["start"] is not None:
            if se.body["cprev"] != have[1]:
                self._equivocation(sid, se)
                return
            if tuple(se.ev["hlc"]) < st.get("hlc", (0, 0)):
                self.frozen.add(sid)
                self.alerts.append(("hlc decreased", se.ev["signer"].hex()[:8]))
                return
            st["hlc"] = tuple(se.ev["hlc"])
            st["have"] = (cseq, se.ehash)
            st.setdefault("seen", {})[cseq] = se.ehash
            self._store(c, se, carrier)
            nxt = st["pending"].pop(cseq + 1, None)
            if nxt is not None:
                self._S(nxt[0], nxt[1])
            return
        prev = st["pending"].get(cseq)
        if prev is not None and prev[0].ehash != se.ehash:
            self._equivocation(sid, se)
            return
        st["pending"][cseq] = (se, carrier)
        if se.op["k"] in ("delete", "deleteconv"):
            self._store(c, se, carrier)         # early apply: deletion only removes (§7.3)
        self._request_missing(sid, have[0] + 1, cseq - 1)

    def _request_missing(self, sid, lo, hi):
        if lo > hi:
            return
        for raw_sig in self.w.relay(self.account).stream_originals(sid, lo, hi):
            if raw_sig:
                o = SignedEvent.parse(raw_sig[0], raw_sig[1])
                if o:
                    self._on_event(o, ("relay",))
        signer_dev = self.w.dev_by_pk.get(sid[0])
        targets = [d for d in self.w.devices.values() if d.account == self.account and d is not self]
        if signer_dev is not None:
            targets.append(signer_dev)
        for d in targets:
            self.w.net.send(self.name, d.name, ("streq", sid, lo, hi, self.name))

    def _serve_stream(self, sid, lo, hi):
        out = []
        c = self.convs.get(sid[1])
        if c is None:
            return out
        if sid[0] == self.pk:
            have = {e.body["cseq"] for e in c.events.values() if e.stream == sid}
            if any(cs not in have for cs in range(lo, hi + 1)) and self.out_streams.get((sid[1], sid[2])):
                self.w.net.send(self.name, self._streq_reply, ("sckpt",) + self.stream_checkpoint(sid, lo, hi)) \
                    if getattr(self, "_streq_reply", None) else None
        for e in c.events.values():
            if e.stream == sid and lo <= e.body["cseq"] <= hi:
                out.append(e)
        for st_id, st in self.streams.items():
            if st_id == sid:
                for cs, (e, _) in st["pending"].items():
                    if lo <= cs <= hi:
                        out.append(e)
        return out

    def stream_checkpoint(self, sid, lo, hi):
        """§7.3: everything the range gives to the state, signed by the stream's own device."""
        c = self.convs[sid[1]]
        top = self.out_streams[(sid[1], sid[2])]
        upto = min(hi, top[0])
        eh = top[1] if upto == top[0] else ZERO32
        mine = [e for e in c.events.values() if e.stream == sid and lo <= e.body["cseq"] <= upto]
        deleted = sorted(m for m, (pk, aud) in c.del_by.items() if pk == sid[0] and aud == sid[2])
        deleted += sorted(e.op["mid"] for e in c.events.values()
                          if e.stream == sid and e.op["k"] == "delete" and lo <= e.body["cseq"] <= hi)
        removed = sorted(t for t, (pk, _) in c.tag_by.items() if pk == sid[0])
        covered = sorted(x for x in c.c_covered
                         if any(e.ev["eid"] == x and e.stream == sid for e in c.events.values()))
        d = {"stream": list(sid), "from": lo, "upto": [upto, eh], "deleted": deleted,
             "removed_tags": removed, "covered": covered, "kept": [[e.raw, e.sig] for e in mine]}
        raw = cbor.enc(d)
        return raw, self.key.sign(CKPT_DOMAIN, raw)

    def _on_stream_checkpoint(self, raw, sig):
        d = cbor.dec(raw)
        sid = tuple(d["stream"])
        if not verify_strict(sid[0], CKPT_DOMAIN, raw, sig):
            return
        c = self.convs.get(sid[1])
        st = self.streams.get(sid)
        if c is None or st is None:
            return
        actor = self._account_of(sid[0])
        for m in d["deleted"]:
            cr, _ = self._versions(c, m)
            # rights (§1): the stream's account must be the author (admin deletions need a Roster event)
            if cr is not None and cr.op.get("author") == actor:
                (c.c_deleted if sid[2] == "S" else c.c_hidden).add(m)
        for t in d["removed_tags"]:
            adds = [e for e in c.events.values() if e.op["k"] == "react" and e.op["add"] and e.ev["eid"] == t]
            if all(e.ev["actor"] == actor for e in adds):
                c.c_R.add(t)
        for x in d.get("covered", []):
            own = [e for e in c.events.values() if e.ev["eid"] == x]
            if not own or all(e.stream == sid for e in own):
                c.c_covered.add(x)
        for r, s in d["kept"]:
            e = SignedEvent.parse(r, s)
            if e is None or e.stream != sid or not (d["from"] <= e.body["cseq"] <= d["upto"][0]):
                return
            self._store(c, e)
        upto = d["upto"][0]
        if upto > st["have"][0]:
            kept = {SignedEvent.parse(r, s).body["cseq"]: SignedEvent.parse(r, s).ehash for r, s in d["kept"]}
            st["have"] = (upto, kept.get(upto, d["upto"][1]))
            if st["start"] is None:
                st["start"] = 1
            for cs in sorted(st["pending"]):
                if cs <= upto:
                    st["pending"].pop(cs)
            nxt = st["pending"].pop(upto + 1, None)
            if nxt is not None:
                self._S(nxt[0], nxt[1])

    def _equivocation(self, key, se):
        self.frozen.add(key)
        self.alerts.append(("equivocation", se.ev["signer"].hex()[:8]))

    # ------------------------------------------------------------------ storing a conv event
    def _store(self, c: Conv, se, carrier=None):
        if se.ehash in c.events:
            return
        if se.body["epoch"] < self._epoch(c) and not self.rules.keep_old_epoch and se.op["k"] != "deleteconv":
            c.dropped_old += 1
            return
        c.events[se.ehash] = se
        c.first_seen.setdefault(se.ehash, self.now())
        if se.ev["actor"] != self.account:
            self.w.relay(self.account).put_original(se)
            if se.ehash not in self.receipts:
                self.receipts.add(se.ehash)
                r = self.emit_acct({"k": "receipt", "of": [list(se.stream), se.body["cseq"],
                                                          se.ev["dseq"], se.ehash]})
                self.carrier[se.ehash] = (self.log, r.ev["dseq"])
        elif carrier:
            self.carrier[se.ehash] = carrier
        if self.rules.read_clip_at_view is False and se.op["k"] in ("read", "deliver"):
            pass  # rev6 clip-on-store is applied in view through _stored_clip
        self._merge_hlc(tuple(se.ev["hlc"]))

    # ------------------------------------------------------------------ view (replica's own fold)
    def _epoch(self, c: Conv):
        e = c.c_epoch
        for se in c.events.values():
            o = se.op
            if o["k"] == "deleteconv" and o["to"] == o["from"] + 1 and se.body["epoch"] == o["from"]:
                if not c.group or self._role(c, se, {"owner"}):
                    e = max(e, o["to"])
        return e

    def _rosters(self, c):
        rs = {h: e for h, e in c.events.items() if e.op["k"] == "roster"}
        valid, changed = {}, True
        while changed:
            changed = False
            for h, r in rs.items():
                if h in valid:
                    continue
                o = r.op
                if o["prev"] == ZERO32:
                    ok = o["version"] == 1 and r.ev["actor"] == o["owner"] == c.owner
                else:
                    p = valid.get(o["prev"])
                    ok = p is not None and o["version"] == p.op["version"] + 1 and \
                        dict(map(tuple, p.op["members"])).get(r.ev["actor"]) in ("owner", "admin") and \
                        (o["owner"] == p.op["owner"] or r.ev["actor"] == p.op["owner"])
                if ok:
                    valid[h] = r
                    changed = True
        return valid

    def _role(self, c, se, roles):
        rs = self._rosters(c)
        r = rs.get(se.op.get("roster"))
        if r is None or dict(map(tuple, r.op["members"])).get(se.ev["actor"]) not in roles:
            return False
        for r2 in rs.values():
            h, desc = r2.op["prev"], False
            while h in rs:
                if h == r.ehash:
                    desc = True
                    break
                h = rs[h].op["prev"]
            if desc and dict(map(tuple, r2.op["members"])).get(se.ev["actor"]) not in roles:
                if dict(map(tuple, r2.op["cut"])).get(se.ev["signer"], 0) < se.body["cseq"]:
                    return False
        return True

    def _versions(self, c, mid):
        cur = self._epoch(c)
        create = None
        cands = [e for e in c.events.values() if e.op["k"] in ("create", "legacy") and e.op["mid"] == mid
                 and e.body["epoch"] == cur]
        for e in cands:
            if e.op["k"] == "create" and e.ev["actor"] != e.op["author"]:
                continue
            if e.op["k"] == "legacy" and e.ev["actor"] != self.account:
                continue
            if self.rules.mid_binding and e.op["k"] == "create" and \
                    e.op["mid"] != H(b"aq-mid-v1", e.op["author"], e.op["nonce"])[:16]:
                continue
            if create is None or (self.rules.mid_binding and e.ehash < create.ehash) or \
                    (not self.rules.mid_binding and c.first_seen[e.ehash] < c.first_seen[create.ehash]):
                create = e
        if create is None:
            return None, []
        author = create.op.get("author")
        vs = [create] + [e for e in c.events.values() if e.op["k"] == "edit" and e.op["mid"] == mid
                         and e.ev["actor"] == author and e.body["epoch"] == cur]
        covered = {d for v in vs if v.op["k"] == "edit" for d in v.op["deps"]} | c.c_covered
        return create, [v for v in vs if v.ev["eid"] not in covered]

    def view(self, conv):
        c = self.convs[conv]
        cur = self._epoch(c)
        evs = [e for e in c.events.values() if e.body["epoch"] == cur]
        mids = {e.op["mid"] for e in evs if e.op["k"] in ("create", "legacy")}
        deleted, hidden, clear = set(c.c_deleted), set(c.c_hidden), None
        creates = {}
        for mid in mids:
            cr, heads = self._versions(c, mid)
            if cr is not None:
                creates[mid] = (cr, heads)
        for e in evs:
            o = e.op
            if o["k"] == "delete":
                if o["scope"] == "E":
                    cr = creates.get(o["mid"])
                    if cr and (e.ev["actor"] == cr[0].op["author"] or self._role(c, e, {"owner", "admin"})):
                        deleted.add(o["mid"])
                elif e.ev["actor"] == self.account:
                    hidden.add(o["mid"])
            elif o["k"] == "clearme" and e.ev["actor"] == self.account:
                k = tuple(o["upto"])
                clear = k if clear is None or k > clear else clear
        msgs = []
        for mid, (cr, heads) in creates.items():
            key = order_key(cr)
            if mid in deleted or mid in hidden or (clear is not None and key <= clear):
                continue
            top = max(heads, key=lambda v: (v.ev["hlc"][0], v.ev["hlc"][1], v.ev["log"], v.ev["eid"]))
            A, x_of = {}, {}
            for e in evs:
                o = e.op
                if o["k"] == "react" and o["mid"] == mid and o["add"]:
                    A.setdefault((e.ev["actor"], o["emoji"]), set()).add(e.ev["eid"])
                    x_of[e.ev["eid"]] = (e.ev["actor"], o["emoji"])
            R = set(c.c_R)
            for e in evs:
                o = e.op
                if o["k"] == "react" and o["mid"] == mid and not o["add"]:
                    x = (e.ev["actor"], o["emoji"])
                    if o["tags"] and all(x_of.get(t) == x for t in o["tags"]):
                        R |= set(o["tags"])
            counts = {}
            for (_, emoji), ts in A.items():
                if ts - R:
                    counts[emoji] = counts.get(emoji, 0) + 1
            msgs.append((key, mid, cr.op["author"], top.op["content"], len(heads) > 1,
                         tuple(sorted(counts.items())), cr.op.get("reply_to")))
        msgs.sort()
        keys = [order_key(cr) for cr, _ in creates.values()]
        max_key = max(keys) if keys else None
        reads, delivers = {}, {}
        for e in sorted(evs, key=lambda x: c.first_seen.get(x.ehash, 0)):
            o = e.op
            if o["k"] in ("read", "deliver"):
                d = reads if o["k"] == "read" else delivers
                k = tuple(o["upto"])
                if self.rules.read_clip_at_view:
                    if max_key is None:
                        continue
                    k = min(k, max_key)
                else:
                    known = [order_key(cr) for cr, _ in creates.values()
                             if c.first_seen.get(cr.ehash, 0) <= c.first_seen.get(e.ehash, 0)]
                    if not known:
                        continue
                    k = min(k, max(known))      # rev6: clipped to the last known at arrival
                a = e.ev["actor"]
                if a not in d or k > d[a]:
                    d[a] = k
        return {"epoch": cur, "messages": msgs, "reads": dict(sorted(reads.items())),
                "delivers": dict(sorted(delivers.items())), "last": msgs[-1][0] if msgs else None}

    # ------------------------------------------------------------------ startup after a crash or restore (§7.3)
    def startup(self):
        """§7.3: before writing ANY event — receipts and acks included — find own head.
        Only own log is read first: syncing other logs would write receipts (finding I30a)."""
        relay = self.w.relay(self.account)
        head = max(self.dseq, relay.head(self.log), self.known_head.get(self.log, 0),
                   *[a.get(self.log, (0,))[0] for a in self.acks.values()])
        if head > self.dseq:
            self.recovering = True
            try:
                self.sync_relay(only=self.log)
            finally:
                self.recovering = False
            mine = self.log_store.get(self.log, {})
            if head in mine:
                self.dseq, self.last_eh = head, mine[head].ehash
                for e in mine.values():
                    if e.is_conv:
                        k = (e.body["conv"], e.body["aud"])
                        if e.body["cseq"] > self.out_streams.get(k, (0,))[0]:
                            self.out_streams[k] = (e.body["cseq"], e.ehash)
                    self.hlc = max(self.hlc, tuple(e.ev["hlc"]))
            else:
                raise RuntimeError("own head not reachable: write into outbox without dseq")

    # ------------------------------------------------------------------ own clock (§3.3, Р5)
    def clock_check(self):
        """Correction only from my own devices; others only raise an alert."""
        own, foreign = [], []
        for log, q in self.Q.items():
            if not q:
                continue
            e = q[0]
            off = e.ev["hlc"][0] - self.now()
            (own if e.ev["actor"] == self.account else foreign).append(off)
        if len(own) >= 2:
            own.sort()
            lo, hi = own[0], own[-1]
            if hi - lo <= 0.1 * max(abs(hi), 1):
                med = own[len(own) // 2]
                self.skew += min(med, SUSPECT)
                self.alerts.append(("clock behind", med))
        elif len(foreign) >= 3:
            self.alerts.append(("others ahead of my clock", len(foreign)))
        self.tick()

    # ------------------------------------------------------------------ revoke helpers (§5.3)
    def default_cutoff(self, pk):
        log = dev_ref(pk)
        cands = [self.applied.get(log, (0, ZERO32))]
        for a in self.acks.values():
            if log in a:
                cands.append(a[log])
        best = max(cands, key=lambda x: x[0])
        store = self.log_store.get(log, {})
        if best[0] and best[0] not in store:
            self.sync_relay()
            store = self.log_store.get(log, {})
        if best[0] and store.get(best[0]) is not None and store[best[0]].ehash == best[1]:
            return list(best)
        return list(self.applied.get(log, (0, ZERO32)))

    def propose_revoke(self, pk, cutoff=None, recovery=None):
        self.refresh_chain(self.account)
        cut = cutoff or self.default_cutoff(pk)
        if recovery is not None:
            op = next_op(self.my_chain(), {"k": "revoke", "dev": pk, "cutoff": list(cut), "mode": "imm"},
                         recovery, kind="rec", hlc=self._tick_hlc())
        else:
            op = next_op(self.my_chain(), {"k": "revoke", "dev": pk, "cutoff": list(cut), "mode": "pend"},
                         self.key, hlc=self._tick_hlc())
        self.submit_op(op)
        return op

    def dset_op(self, op, kind="dev", key=None, hlc=None, prev=None):
        if prev is None:
            self.refresh_chain(self.account)
        o = next_op(self.my_chain(), op, key or self.key, kind=kind, hlc=hlc or self._tick_hlc(), prev=prev)
        self.submit_op(o)
        return o

    # ------------------------------------------------------------------ relay sync (§7.3 L, §8.5)
    def sync_relay(self, only=None):
        if not self.ev1:
            return
        relay = self.w.relay(self.account)
        st = self.my_chain().state()
        for pk in sorted(st.active | set(st.revoked)):
            log = dev_ref(pk)
            if only is not None and log != only:
                continue
            after = self.applied.get(log, (0, ZERO32))[0]
            for f, l, eh, blob in relay.get_segments(log, after):
                pt = open_sealed(relay.k, relay.seg_aad(log, f, l, eh), blob)
                if pt is None:
                    self.alerts.append(("segment rejected", log.hex()[:8]))
                    break
                ents = [SignedEvent.parse(r, s) for r, s in cbor.dec(pt)]
                if any(e is None for e in ents) or [e.ev["dseq"] for e in ents] != list(range(f, l + 1)) \
                        or ents[-1].ehash != eh or any(e.ev["log"] != log for e in ents):
                    self.alerts.append(("segment header mismatch", log.hex()[:8]))
                    break
                for e in ents:
                    self._on_event(e, ("relay",))
        if only is None:
            self.tick()

    # ------------------------------------------------------------------ revocation (§5.3–5.4)
    def _undo_floor(self, pk):
        """max over replicas of their post-revoke Checkpoint compacted[X] (§5.4)."""
        log = dev_ref(pk)
        return max([cp[1].get(log, (0,))[0] for cp in self.ckpts.values()] + [self.compacted.get(log, (0,))[0]])

    def _on_chain_change(self, acc):
        st = self.chains[acc].state()
        for pk, cut in st.revoked.items():
            if acc == self.account and pk != self.pk and (pk, cut) not in self.undone:
                if self.pk in st.active:
                    self.checkpoint()
                self._try_undo()
            elif acc != self.account:
                self._drop_beyond(pk, cut[0], None)

    def _try_undo(self):
        st = self.my_chain().state()
        for pk, cut in st.revoked.items():
            if (pk, cut) in self.undone or pk == self.pk:
                continue
            # wait for a post-revoke Checkpoint of every active replica
            ok = True
            for r in st.active:
                if r == self.pk:
                    continue
                cp = self.ckpts.get(r)
                if cp is None or not any(self.my_chain().includes(cp[0], h) for h in self._revoke_heads(pk)):
                    ok = False
            if not ok:
                continue
            boundary = max(cut[0], self._undo_floor(pk))
            chain_ok = self._valid_chain(pk, cut)
            self._drop_beyond(pk, boundary, chain_ok)
            self.undone.add((pk, cut))
            if self.pk in st.active:
                self._send_notice(pk, boundary)

    def _revoke_heads(self, pk):
        ch = self.my_chain()
        return [h for h, o in ch.ops.items() if o.kind in ("revoke", "confirm", "cosign", "reset")
                and pk in ch.state_at(h).revoked]

    def _valid_chain(self, pk, cut):
        log = dev_ref(pk)
        store = self.log_store.get(log, {})
        ok, h = set(), cut[1]
        by_eh = {e.ehash: e for e in store.values()}
        while h in by_eh:
            ok.add(h)
            h = by_eh[h].ev["prev"]
        return ok

    def _drop_beyond(self, pk, boundary, chain_ok):
        for c in self.convs.values():
            for h, e in list(c.events.items()):
                if e.ev["signer"] != pk:
                    continue
                if e.ev["dseq"] > boundary or (chain_ok is not None and e.ev["dseq"] <= boundary
                                               and e.ev["dseq"] <= self.my_chain().state().revoked.get(pk, (0,))[0]
                                               and h not in chain_ok and e.ev["actor"] == self.account):
                    del c.events[h]

    def _send_notice(self, pk, boundary):
        streams = {}
        for c in self.convs.values():
            for e in c.events.values():
                if e.ev["signer"] == pk and e.body["aud"] == "S" and e.ev["dseq"] <= boundary:
                    cur = streams.get(c.id)
                    if cur is None or e.body["cseq"] > cur[0]:
                        streams[c.id] = (e.body["cseq"], e.ehash)
        d = {"dev": pk, "streams": sorted([cv, cs, eh] for cv, (cs, eh) in streams.items()),
             "by": self.pk, "account": self.account}
        raw = cbor.enc(d)
        sig = self.key.sign(NOTICE_DOMAIN, raw)
        for cv in streams:
            for acc in self.convs[cv].members - {self.account}:
                for p in self.account_devices(acc):
                    dev = self.w.dev_by_pk.get(p)
                    if dev:
                        self.w.net.send(self.name, dev.name, ("notice", raw, sig))

    def _on_notice(self, raw, sig):
        d = cbor.dec(raw)
        acc = d["account"]
        st = self.chain(acc).state()
        if d["by"] not in st.active or not verify_strict(d["by"], NOTICE_DOMAIN, raw, sig) \
                or d["dev"] not in st.revoked:
            return
        for cv, cs, eh in d["streams"]:
            sid = (d["dev"], cv, "S")
            self.stream_cut[sid] = (cs, eh)
            c = self.convs.get(cv)
            if not c:
                continue
            chain, by = set(), {e.ehash: e for e in c.events.values() if e.stream == sid}
            h = eh
            while h in by:
                chain.add(h)
                h = by[h].body["cprev"]
            for h2, e in list(c.events.items()):
                if e.stream == sid and h2 not in chain:
                    del c.events[h2]

    # ------------------------------------------------------------------ replication, compaction (§8.2)
    def _update_full(self):
        reps = [r for r in self.replicas() if r != self.pk]
        for log, store in self.log_store.items():
            for d, e in store.items():
                if (log, d) in self.full_at or d > self.applied.get(log, (0,))[0]:
                    continue
                if all(self.acks.get(r, {}).get(log, (0, None))[0] >= d for r in reps):
                    if self.rules.full_at_rule == "rev6":
                        self.full_at[(log, d)] = self.now()
                    else:
                        self.full_at[(log, d)] = max(self.now(), self.server_now())

    def _age(self, ehash, c):
        car = self.carrier.get(ehash)
        if car is None or car not in self.full_at:
            return -1
        return min(self.now(), self.server_now()) - self.full_at[car]

    def compact(self):
        st = self.my_chain().state()
        frozen_logs = {dev_ref(pk) for pk in st.revoked} | {dev_ref(p["X"]) for p in st.pending.values()}
        for c in self.convs.values():
            cur = self._epoch(c)
            # DeleteConv: prior epochs go when the transition is old enough
            for e in list(c.events.values()):
                o = e.op
                if o["k"] == "deleteconv" and o["to"] == cur and e.ev["log"] not in frozen_logs \
                        and self._age(e.ehash, c) >= COMPACT_AGE:
                    for h, x in list(c.events.items()):
                        if x.body["epoch"] < cur:
                            del c.events[h]
                    c.c_epoch = max(c.c_epoch, cur)
                    c.c_deleted, c.c_hidden = set(), set()
            by_mid = {}
            for e in c.events.values():
                if "mid" in e.op and e.body["epoch"] == cur:
                    by_mid.setdefault(e.op["mid"], []).append(e)
            for mid, es in by_mid.items():
                if any(e.ev["log"] in frozen_logs or self._age(e.ehash, c) < COMPACT_AGE for e in es):
                    continue
                cr, heads = self._versions(c, mid)
                dels = [e for e in es if e.op["k"] == "delete"]
                if any(d.op["scope"] == "E" for d in dels) and cr is not None:
                    c.c_deleted.add(mid)
                    d0 = min((d for d in dels if d.op["scope"] == "E"), key=lambda d: d.ehash)
                    c.del_by[mid] = (d0.ev["signer"], "S")
                    for e in es:
                        del c.events[e.ehash]
                    continue
                if any(d.op["scope"] == "M" and d.ev["actor"] == self.account for d in dels):
                    c.c_hidden.add(mid)
                    d0 = min((d for d in dels if d.op["scope"] == "M"), key=lambda d: d.ehash)
                    c.del_by[mid] = (d0.ev["signer"], "O")
                    for e in es:
                        del c.events[e.ehash]
                    continue
                keep = {cr.ehash} if cr else set()
                keep |= {h.ehash for h in heads}
                if cr is not None and cr not in heads:
                    c.c_covered.add(cr.ev["eid"])   # F7: the kept Create must stay covered
                rem_tags = set()
                for e in es:
                    if e.op["k"] == "react" and not e.op["add"]:
                        rem_tags |= set(e.op["tags"])
                        for t in e.op["tags"]:
                            c.tag_by[t] = (e.ev["signer"], e.ev["actor"])
                c.c_R |= rem_tags
                for e in es:
                    if e.op["k"] == "react" and e.op["add"] and e.ev["eid"] not in rem_tags:
                        keep.add(e.ehash)
                for e in es:
                    if e.ehash not in keep:
                        del c.events[e.ehash]
            # Read / Deliver / ClearForMe: keep the maximum per actor
            for k in ("read", "deliver", "clearme"):
                best = {}
                for e in c.events.values():
                    if e.op["k"] == k and e.body["epoch"] == cur:
                        a = e.ev["actor"]
                        if a not in best or tuple(e.op["upto"]) > tuple(best[a].op["upto"]):
                            best[a] = e
                for e in list(c.events.values()):
                    if e.op["k"] == k and e.body["epoch"] == cur and best[e.ev["actor"]] is not e \
                            and self._age(e.ehash, c) >= COMPACT_AGE and e.ev["log"] not in frozen_logs:
                        del c.events[e.ehash]
        for log, (d, eh) in self.applied.items():
            if log in frozen_logs:
                continue
            ok = [dd for (lg, dd), t in self.full_at.items()
                  if lg == log and min(self.now(), self.server_now()) - t >= COMPACT_AGE]
            if ok:
                top = max(ok)
                self.compacted[log] = (top, self.log_store[log][top].ehash)

    # ------------------------------------------------------------------ checkpoint and snapshot (§8.3)
    def snapshot_blob(self):
        convs = []
        for c in self.convs.values():
            # REV7: snapshots for another device omit the body of messages
            # validly deleted by a remote participant. Keep the signed deletion
            # itself so a later restoration can still be authenticated.
            # This does not implement bounded trash or post-revocation recovery.
            excluded = set()
            if getattr(self.rules, "trusted_revocation", False):
                cur = self._epoch(c)
                for d in c.events.values():
                    if d.body["epoch"] != cur or d.op["k"] != "delete" or d.op["scope"] != "E":
                        continue
                    cr, _ = self._versions(c, d.op["mid"])
                    if cr is not None and cr.op["author"] != self.account and (
                        d.ev["actor"] == cr.op["author"] or self._role(c, d, {"owner", "admin"})
                    ):
                        excluded.add(d.op["mid"])
            convs.append({"id": c.id, "members": sorted(c.members), "group": c.group, "owner": c.owner,
                          "events": [[e.raw, e.sig] for e in c.events.values()
                                     if not (e.op["k"] in ("create", "edit", "legacy")
                                             and e.op.get("mid") in excluded)],
                          "c_epoch": c.c_epoch, "c_deleted": sorted(c.c_deleted),
                          "c_hidden": sorted(c.c_hidden), "c_R": sorted(c.c_R),
                          "c_covered": sorted(c.c_covered)})
        streams = [[list(sid), st["start"] or 0, st["have"][0], st["have"][1]] for sid, st in self.streams.items()
                   if st["start"] is not None]
        return cbor.enc({"convs": convs, "streams": streams,
                         "applied": {lg: list(x) for lg, x in self.applied.items()},
                         "compacted": {lg: list(x) for lg, x in self.compacted.items()},
                         "receipts": sorted(self.receipts)})

    def checkpoint(self):
        blob = self.snapshot_blob()
        h = H(b"aq-snapshot-v1", blob)
        heads = {lg: list(x) for lg, x in self.applied.items()}
        comp = {lg: list(x) for lg, x in self.compacted.items()}
        se = self.emit_acct({"k": "checkpoint", "heads": heads, "compacted": comp, "snapshot": h})
        self.ckpts[self.pk] = (se.ev["dset"], {lg: tuple(x) for lg, x in self.compacted.items()})
        self.w.relay(self.account).put_snapshot(h, (se.raw, se.sig), blob)
        return se

    def load_snapshot(self, h):
        wire, blob = self.w.relay(self.account).snapshots[h]
        cp = SignedEvent.parse(*wire)
        if cp is None or cp.op["k"] != "checkpoint" or cp.op["snapshot"] != H(b"aq-snapshot-v1", blob) \
                or cp.ev["actor"] != self.account or cp.ev["signer"] not in self.my_chain().state().active:
            raise ValueError("snapshot rejected")
        d = cbor.dec(blob)
        for cd in d["convs"]:
            c = self.convs.setdefault(cd["id"], Conv(cd["id"], cd["members"], cd["group"], cd["owner"]))
            for r, s in cd["events"]:
                e = SignedEvent.parse(r, s)
                if e is None:
                    raise ValueError("snapshot event rejected")
                c.events[e.ehash] = e
                c.first_seen.setdefault(e.ehash, self.now())
            c.c_epoch, c.c_deleted, c.c_hidden, c.c_R = cd["c_epoch"], set(cd["c_deleted"]), \
                set(cd["c_hidden"]), set(cd["c_R"])
            c.c_covered = set(cd["c_covered"])
        for sid, start, hc, heh in d["streams"]:
            self.streams[tuple(sid)] = {"start": start, "have": (hc, heh), "pending": {}}
        for lg, (dd, eh) in d["applied"].items():
            self.applied[lg] = (dd, eh)
        self.receipts |= set(d["receipts"])

    # ------------------------------------------------------------------ verification after restore (§8.5)
    def _attest(self, nonce, convs):
        d = {"nonce": nonce, "dset": self.my_chain().heads(),
             "heads": {lg: list(x) for lg, x in self.applied.items()},
             "epochs": sorted([cv, self._epoch(self.convs[cv])] for cv in convs if cv in self.convs)}
        raw = cbor.enc(d)
        return raw, self.key.sign(ATTEST_DOMAIN, raw), self.pk

    def mark_restored(self):
        for c in self.convs.values():
            c.verify = "Unverified"

    def verify_all(self, wait=None):
        """§8.5: (1) completeness against known heads, (2) fresh attestation."""
        self.sync_relay()
        relay = self.w.relay(self.account)
        st = self.my_chain().state()
        for pk in st.active:
            log = dev_ref(pk)
            if relay.head(log) < self.known_head.get(log, 0) and self.applied.get(log, (0,))[0] < self.known_head.get(log, 0):
                self.alerts.append(("relay serves stale log", log.hex()[:8]))
                return False
        others = [pk for pk in st.active if pk != self.pk]
        unverified = [c.id for c in self.convs.values() if c.verify == "Unverified"]
        if not unverified:
            return True
        if not others:
            for cid in unverified:
                self.convs[cid].verify = "ServerOnly"
            return True
        nonce = os.urandom(32)
        self.w.attest_box[self.name] = []
        for pk in others:
            self.w.net.send(self.name, self.w.name_of(pk), ("attest_req", nonce, unverified, self.name))
        (wait or self.w.net.run)()
        for raw, sig, by in self.w.attest_box.get(self.name, []):
            if by not in others or not verify_strict(by, ATTEST_DOMAIN, raw, sig):
                continue
            d = cbor.dec(raw)
            if d["nonce"] != nonce:
                continue
            if any(self.applied.get(lg, (0,))[0] < x[0] for lg, x in d["heads"].items()):
                self.sync_relay()
                continue
            mine = {cv: self._epoch(self.convs[cv]) for cv in unverified}
            if all(mine.get(cv) == e for cv, e in d["epochs"]):
                for cid in unverified:
                    self.convs[cid].verify = "Verified"
                return True
        return False
