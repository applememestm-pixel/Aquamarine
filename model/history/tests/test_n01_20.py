"""N1–N21 (§12), each compared with the reference fold."""
import copy

from conftest import converged, texts
from histmodel import cbor
from histmodel.crypto import SigningKey, dev_ref
from histmodel.events import EV_DOMAIN, SignedEvent
from histmodel.rules import DAY, Q_MAX


def two(w, a=2, b=1):
    A = w.account("alice", a)
    B = w.account("bob", b)
    c = w.conv(["alice", "bob"])
    w.settle()
    return A, B, c


def resign(se, key, **changes):
    ev = copy.deepcopy(se.ev)
    for k, v in changes.items():
        if k in ev:
            ev[k] = v
        elif k in ev["body"]:
            ev["body"][k] = v
        else:
            ev["body"]["op"][k] = v
    return SignedEvent.build(ev, key)


def test_n01_future_hlc_quarantined_then_overtaken(w):
    (a1, a2), (b1,), c = two(w)
    m = a1.send_text(c, "v1")
    w.settle()
    a2.skew = 365 * DAY                       # compromised own device: clock a year ahead
    a2.edit(c, m.op["mid"], "from the future")
    w.settle()
    assert texts(b1.view(c)) == ["v1"]        # quarantined: not folded before its time
    assert any(x[0] == "suspect clock" for x in b1.alerts)
    w.advance(366 * DAY)
    w.settle()
    a2.skew = 0
    a1.edit(c, m.op["mid"], "saw it, replaced it")   # deps cover the future version
    v = converged(w, c)
    assert texts(v) == ["saw it, replaced it"]


def test_n02_tampered_segment_rejected_then_fetched(w):
    (a1, a2), (b1,), c = two(w)
    a1.send_text(c, "x")
    w.settle()
    new = w.add_device("alice", a1)
    w.relay(a1.account).tamper.add(a1.log)
    new.sync_relay()
    assert any(x[0] == "segment rejected" for x in new.alerts)
    w.relay(a1.account).tamper.clear()
    converged(w, c)


def test_n03_gap_not_skipped(w):
    (a1, a2), (b1,), c = two(w)
    e1 = a1.send_text(c, "1")
    e2 = a1.send_text(c, "2")
    e3 = a1.send_text(c, "3")
    fresh = w.add_device("alice", a1)
    fresh._on_event(e1, ("relay",))
    fresh._on_event(e3, ("relay",))           # n+2 before n+1
    assert texts(fresh.view(c)) == ["1"]
    fresh._on_event(e2, ("relay",))
    assert texts(fresh.view(c)) == ["1", "2", "3"]
    converged(w, c)


def test_n04_replayed_segment_changes_nothing(w):
    (a1, a2), (b1,), c = two(w)
    e = a1.send_text(c, "x")
    w.settle()
    before = b1.view(c)
    for _ in range(3):
        b1._on_event(e, ("dev", a1.name))
    assert b1.view(c) == before


def test_n05_n06_n07_moved_events_fail(w):
    (a1, a2), (b1,), c = two(w)
    e = a1.send_text(c, "x")
    other = w.conv(["alice", "bob"], group=True)
    ev = copy.deepcopy(e.ev)
    ev["body"]["conv"] = other
    assert SignedEvent.parse(cbor.enc(ev), e.sig) is None            # N5: conv under signature
    ev = copy.deepcopy(e.ev)
    ev["log"] = a2.log
    assert SignedEvent.parse(cbor.enc(ev), e.sig) is None            # N6
    forged = resign(e, a1.key, log=a2.log)
    assert SignedEvent.parse(forged.raw, forged.sig) is None         # N6: log ≠ DevRef(signer)
    moved = resign(e, a1.key, actor=b1.account, author=b1.account)  # N7: actor V, signer of U
    b1._on_event(SignedEvent.parse(moved.raw, moved.sig), ("dev", a1.name))
    converged(w, c)
    assert w.oracle(c, "bob")["messages"][0][2] == a1.account


def test_n08_ciphertext_substitution(w):
    (a1, a2), (b1,), c = two(w)
    a1.send_text(c, "x")
    a2.send_text(c, "y")
    w.settle()
    r = w.relay(a1.account)
    s1 = r.segments[a1.log][1]
    r.segments[a2.log][1] = (1, 1, s1[2], s1[3])   # a1's blob under a2's log
    new = w.add_device("alice", a1)
    new.sync_relay()
    assert any("segment" in x[0] for x in new.alerts)


def test_n09_revoked_device_later_event_rejected(w):
    (a1, a2), (b1,), c = two(w)
    a2.send_text(c, "before")
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, recovery=rec)
    w.settle()
    a2.skew = -10 * DAY                             # "old" HLC does not help
    late = a2.send_text(c, "after revoke")
    w.settle()
    v = converged(w, c)
    assert texts(v) == ["before"]
    assert late.ehash not in b1.convs[c].events


def test_n10_revoked_cannot_return(w):
    (a1, a2), (b1,), c = two(w)
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, recovery=rec)
    w.settle()
    a1.dset_op({"k": "add", "dev": a2.pk})
    assert a2.pk not in a1.my_chain().state().active


def test_n12_equivocation_freezes_log(w):
    (a1, a2), (b1,), c = two(w)
    e = a2.send_text(c, "real")
    w.settle()
    twin = resign(e, a2.key, content="other history")
    a1._on_event(twin, ("dev", a2.name))
    assert a2.log in a1.frozen or (a2.pk, c, "S") in a1.frozen
    assert any(x[0] == "equivocation" for x in a1.alerts)


def test_n13_old_copy_merged_not_replacing(w):
    (a1, a2), (b1,), c = two(w)
    m = b1.send_text(c, "will be deleted")
    w.settle()
    old = a1.snapshot_blob()
    b1.delete(c, m.op["mid"])
    w.settle()
    h = b"\x01" * 32
    a1.w.relay(a1.account).snapshots[h] = (a1.checkpoint().wire(), old)
    # merging an old snapshot can only add: re-load events of the old copy
    for cd in cbor.dec(old)["convs"]:
        for r, s in cd["events"]:
            a1._on_event(SignedEvent.parse(r, s), ("relay",))
    v = converged(w, c)
    assert "will be deleted" not in texts(v)


def test_n14_long_absent_device_does_not_resurrect(w):
    (a1, a2), (b1,), c = two(w)
    m = b1.send_text(c, "m")
    w.settle()
    w.net.cut.add(("down", a2.name))
    b1.delete(c, m.op["mid"])
    w.settle()
    w.advance(730 * DAY)
    w.net.cut.clear()
    for e in list(a2.convs[c].events.values()):
        a1._on_event(e, ("dev", a2.name))     # it pushes its old events around again
    v = converged(w, c)
    assert v["messages"] == []


def test_n15_mid_collision(w):
    (a1, a2), (b1,), c = two(w)
    m = a1.send_text(c, "real")
    w.settle()
    nonce = m.op["nonce"]
    fake = b1.emit(c, {"k": "create", "mid": m.op["mid"], "nonce": nonce, "author": b1.account,
                       "content": "hijack", "reply_to": None, "ttl": None})
    w.settle()
    if w.rules.mid_binding:
        v = converged(w, c)
        assert texts(v) == ["real"]          # bound mid: the copy is invalid everywhere
    else:
        # rev6 "the first stays": the outcome depends on arrival order — finding F2
        views = {d.name: texts(d.view(c)) for d in w.devices.values()}
        assert all(t in (["real"], ["hijack"]) for t in views.values())


def test_n16_rights(w):
    (a1, a2), (b1,), c = two(w)
    m = a1.send_text(c, "mine")
    w.settle()
    b1.emit(c, {"k": "edit", "mid": m.op["mid"], "deps": [m.ev["eid"]], "content": "bob edits alice"})
    b1.emit(c, {"k": "delete", "mid": m.op["mid"], "scope": "E", "roster": None})
    v = converged(w, c)
    assert texts(v) == ["mine"]


def test_n17_read_far_future_clipped(w):
    (a1, a2), (b1,), c = two(w)
    a1.send_text(c, "1")
    w.settle()
    b1.read_upto(c, key=(2**47, 0, b"\xff" * 16, b"\xff" * 16))
    a1.send_text(c, "2")
    v = converged(w, c)
    assert v["reads"][b1.account] <= v["messages"][-1][0]


def test_n18_strict_decoding_and_signature():
    k = SigningKey()
    ev = {"v": 1, "eid": b"e" * 16, "actor": b"a" * 16, "signer": k.pk, "log": dev_ref(k.pk), "dseq": 1,
          "prev": bytes(32), "dset": bytes(32), "hlc": [1, 0],
          "body": {"t": "acct", "op": {"k": "ack", "heads": {}}}}
    good = SignedEvent.build(ev, k)
    assert SignedEvent.parse(good.raw, good.sig) is not None
    extra = dict(ev, extra=1)
    assert SignedEvent.parse(cbor.enc(extra), k.sign(EV_DOMAIN, cbor.enc(extra))) is None
    noncanon = good.raw.replace(b"\x01", b"\x18\x01", 1)          # non-shortest integer
    assert SignedEvent.parse(noncanon, k.sign(EV_DOMAIN, noncanon)) is None
    L = 2**252 + 27742317777372353535851937790883648493
    s = int.from_bytes(good.sig[32:], "little") + L                # same point, non-canonical S
    if s < 2**256:
        assert SignedEvent.parse(good.raw, good.sig[:32] + s.to_bytes(32, "little")) is None


def test_n19_restored_snapshot_does_not_reuse_dseq(w):
    (a1, a2), (b1,), c = two(w)
    a2.send_text(c, "1")
    w.settle()
    saved = (a2.dseq, a2.last_eh, dict(a2.out_streams), a2.hlc)
    a2.send_text(c, "2")
    a2.send_text(c, "3")
    w.settle()
    a2.dseq, a2.last_eh, a2.out_streams, a2.hlc = saved[0], saved[1], saved[2], saved[3]
    a2.log_store[a2.log] = {d: e for d, e in a2.log_store[a2.log].items() if d <= saved[0]}
    a2.applied[a2.log] = (saved[0], saved[1])
    a2.startup()
    a2.send_text(c, "4")
    converged(w, c)
    assert not any(x[0] == "equivocation" for d in w.devices.values() for x in d.alerts)


def test_n20_crash_restart_converges(w):
    (a1, a2), (b1,), c = two(w)
    for i in range(5):
        a1.send_text(c, f"m{i}")
        if i == 2:
            w.net.run()
            crashed = {k: copy.deepcopy(v) for k, v in a2.__dict__.items() if k not in ("w", "key")}
    w.settle()
    a2.__dict__.update(crashed)            # power lost: state of the last committed transaction
    a2.startup()
    converged(w, c)


def test_n21_quarantine_limit(w):
    (a1, a2), (b1,), c = two(w)
    a2.skew = 30 * DAY
    for i in range(Q_MAX + 5):
        a2.emit(c, {"k": "read", "upto": [0, 0, bytes(16), bytes(16)]})
    a1.send_text(c, "others unaffected")
    w.settle()
    assert a2.log in b1.paused or len(b1.Q.get(a2.log, [])) <= Q_MAX
    assert "others unaffected" in texts(b1.view(c))
