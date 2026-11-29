"""Epochs and verification (N28, N29, N40, N41, N48, N49, N53, N63, N65) and
streams (N42–N47, N56, N57, N61, N62)."""
import copy
import itertools

import pytest

from conftest import converged, texts
from histmodel.device import ConvNotVerified
from histmodel.events import SignedEvent
from histmodel.rules import DAY, FIXED, REV6
from histmodel.world import World


def setup(w, a=2, b=1):
    A = w.account("alice", a)
    B = w.account("bob", b)
    c = w.conv(["alice", "bob"])
    w.settle()
    return A, B, c


# ---------------------------------------------------------------- epochs

def test_n28_old_epoch_event_not_applied(w):
    (a1, a2), (b1,), c = setup(w)
    old = a1.send_text(c, "epoch 0")
    w.settle()
    b1.delete_conv(c)
    w.settle()
    late = copy.deepcopy(old.ev)
    late["eid"] = b"\x11" * 16
    late["body"]["op"]["mid"] = b"\x12" * 16
    a1._on_event(SignedEvent.build(late, a1.key), ("dev", a1.name))
    v = converged(w, c)
    assert v["epoch"] == 1 and v["messages"] == []


def test_n29_epoch_jump_rules(w):
    (a1, a2), (b1,), c = setup(w)
    bad = b1.emit(c, {"k": "deleteconv", "from": 0, "to": 2, "roster": None})
    w.settle()
    assert a1.view(c)["epoch"] == 0           # to ≠ from + 1
    ev = copy.deepcopy(bad.ev)
    ev["body"]["epoch"] = 1
    ev["body"]["op"].update({"from": 1, "to": 2})
    w.settle()
    jump = b1.emit(c, {"k": "deleteconv", "from": 0, "to": 1, "roster": None})
    b1.emit(c, {"k": "deleteconv", "from": 1, "to": 2, "roster": None})
    v = converged(w, c)
    assert v["epoch"] == 2


@pytest.mark.parametrize("perm", list(itertools.permutations(range(3))))
def test_n49_concurrent_deleteconv_any_order(perm):
    w = World(seed=sum(perm), rules=FIXED, dup=0.3)
    (a1, a2), (b1,), c = setup(w)
    a1.send_text(c, "old")
    w.settle()
    w.net.cut.add(frozenset((a1.name, b1.name)))
    w.net.cut.add(frozenset((a2.name, b1.name)))
    w.net.cut.add(frozenset((a1.name, a2.name)))
    evs = [a1.delete_conv(c), b1.delete_conv(c)]
    evs.append(b1.send_text(c, "new epoch"))
    w.net.cut.clear()
    w.net.pool.clear()
    for i in perm:
        for d in (a1, a2):
            d._on_event(evs[i], ("dev", b1.name if i else a1.name))
    v = converged(w, c)
    assert v["epoch"] == 1 and texts(v) == ["new epoch"]


def test_n40_restored_conv_read_only(w):
    (a1, a2), (b1,), c = setup(w)
    a1.send_text(c, "x")
    w.settle()
    a1.mark_restored()
    with pytest.raises(ConvNotVerified):
        a1.send_text(c, "should not go")
    with pytest.raises(ConvNotVerified):
        a1.delete_conv(c)


def test_n41_n48_verify_by_own_account_only(w):
    (a1, a2), (b1,), c = setup(w)
    a1.send_text(c, "before")
    w.settle()
    a1.mark_restored()
    b1.send_text(c, "stale peer, same epoch")   # N48: not evidence
    w.net.run()
    assert a1.convs[c].verify == "Unverified"
    a2.delete_conv(c)                            # a newer transition on my other device
    w.settle()
    assert a1.verify_all() is True
    v = converged(w, c)
    assert a1.convs[c].verify == "Verified" and v["epoch"] == 1


def test_server_only_when_no_other_device(w):
    (a1,), (b1,), c = setup(w, a=1)
    a1.mark_restored()
    assert a1.verify_all() is True
    assert a1.convs[c].verify == "ServerOnly"


def test_n53_relay_rollback_keeps_unverified(w):
    (a1, a2), (b1,), c = setup(w)
    for i in range(3):
        a2.send_text(c, f"m{i}")
    w.settle()
    a1.mark_restored()
    w.relay(a1.account).hide_after[a2.log] = 1
    a1.known_head[a2.log] = 3
    a1.applied[a2.log] = (1, a1.log_store[a2.log][1].ehash)
    assert a1.verify_all() is False
    assert any(x[0] == "relay serves stale log" for x in a1.alerts)


def test_n63_undo_deleteconv_returns_epoch_with_tombstones(wf):
    w = wf
    (a1, a2), (b1,), c = setup(w)
    gone = b1.send_text(c, "deleted in epoch 0")
    stays = b1.send_text(c, "kept in epoch 0")
    w.settle()
    b1.delete(c, gone.op["mid"])
    w.settle()
    cut = list(a1.applied.get(a2.log, (0, bytes(32))))
    a2.delete_conv(c)                            # by X, undone below
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=cut, recovery=rec)
    v = converged(w, c)
    assert v["epoch"] == 0 and texts(v) == ["kept in epoch 0"]


def test_n63_rev6_drops_old_epoch_events():
    """Finding F4: rev6 drops old-epoch events arriving after a transition; undoing the
    transition then misses them."""
    w = World(seed=4, rules=REV6)
    (a1, a2), (b1,), c = setup(w)
    w.net.cut.add(frozenset((b1.name, a1.name)))
    late = b1.send_text(c, "sent before the transition, delivered after")
    cut = list(a1.applied.get(a2.log, (0, bytes(32))))
    a2.delete_conv(c)
    w.net.run()
    w.net.cut.clear()
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=cut, recovery=rec)
    w.settle()
    assert "sent before the transition, delivered after" not in texts(a1.view(c))
    assert "sent before the transition, delivered after" in texts(w.oracle(c, "alice"))


def test_n65_undo_clearforme_and_deleteconv(wf):
    w = wf
    (a1, a2), (b1,), c = setup(w)
    b1.send_text(c, "x")
    w.settle()
    cut = list(a1.applied.get(a2.log, (0, bytes(32))))
    a2.clear_for_me(c)
    w.settle()
    assert texts(a1.view(c)) == []
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=cut, recovery=rec)
    v = converged(w, c)
    assert texts(v) == ["x"]


# ---------------------------------------------------------------- streams

def test_n42_n47_peer_dseq_gaps_are_normal(w):
    (a1, a2), (b1,), c = setup(w)
    w.account("carol", 1)
    other = w.conv(["bob", "carol"])
    w.settle()
    for i in range(5):
        b1.send_text(other, f"to carol {i}")        # bob's dseq moves, I never see these
        b1.send_text(c, f"to alice {i}")
    v = converged(w, c)
    assert len(v["messages"]) == 5


def test_n43_cseq_gap_waits_and_requests(w):
    (a1, a2), (b1,), c = setup(w)
    w.net.cut.add(frozenset((b1.name, a1.name)))
    w.net.cut.add(frozenset((b1.name, a2.name)))
    e1 = b1.send_text(c, "1")
    e2 = b1.send_text(c, "2")
    w.net.cut.clear()
    w.net.pool = [p for p in w.net.pool if p[2][1] != e1.raw]
    a1._on_event(e2, ("dev", b1.name))
    assert texts(a1.view(c)) == []                 # waits for 1
    v = converged(w, c)
    assert texts(v) == ["1", "2"]


def test_n44_two_receipts_applied_once(w):
    (a1, a2), (b1,), c = setup(w)
    e = b1.send_text(c, "once")
    w.settle()
    n_receipts = sum(1 for d in (a1, a2) for x in d.log_store.get(d.log, {}).values()
                     if not x.is_conv and x.op["k"] == "receipt")
    assert n_receipts >= 1
    v = converged(w, c)
    assert texts(v) == ["once"]


def test_n45_order_independent_content():
    for order in ((0, 1), (1, 0)):
        w = World(seed=9, rules=FIXED)
        (a1, a2), (b1,), c = setup(w)
        w.net.cut.add(frozenset((a1.name, b1.name)))
        w.net.cut.add(frozenset((a2.name, b1.name)))
        A = a1.send_text(c, "A")
        w.net.run()
        B = a2.edit(c, A.op["mid"], "B")
        w.net.pool = [p for p in w.net.pool if p[1] != b1.name]
        for i in order:
            b1._on_event((A, B)[i], ("dev", a1.name))
            b1._on_event((A, B)[i], ("dev", a1.name))        # duplicates
        assert texts(b1.view(c)) == ["B"]


def test_n46_forwarding_rules(w):
    (a1, a2), (b1,), c = setup(w)
    w.account("carol", 1)
    g = w.conv(["alice", "bob", "carol"], group=True)
    w.settle()
    car = w.devices["carol1"]
    e = a1.send_text(g, "shared")
    own = a1.emit(g, {"k": "delete", "mid": e.op["mid"], "scope": "M", "roster": None})
    w.settle()
    fresh = w.add_device("bob", b1)
    w.settle()
    car_copy = car.convs[g].events[e.ehash]
    fresh.alerts.clear()
    fresh._on_event(car_copy, ("dev", car.name))      # Shared forwarded by a participant
    fresh._on_event(own, ("dev", car.name))           # Own forwarded by someone else
    assert e.ehash in fresh.convs[g].events
    assert own.ehash not in fresh.convs[g].events
    assert any(x[0] == "forward refused" for x in fresh.alerts)


def test_n56_n57_stream_checkpoint_complete(wf):
    w = wf
    (a1,), (b1, b2), c = setup(w, a=1, b=2)
    m = a1.send_text(c, "m")
    w.settle()
    add = b1.react(c, m.op["mid"], "🔥")
    w.settle()
    tags = [e.ev["eid"] for e in b2.convs[c].events.values() if e.op["k"] == "react"]
    b2.emit(c, {"k": "react", "mid": m.op["mid"], "emoji": "🔥", "add": False, "tags": tags})
    b2.read_upto(c)
    w.settle()
    for _ in range(2):
        for d in w.devices.values():
            d.ack()
        w.settle()
        w.advance(31 * DAY)
    for d in w.devices.values():
        d.compact()
    b2_left = sorted(e.body["cseq"] for e in b2.convs[c].events.values() if e.stream == (b2.pk, c, "S"))
    assert 1 not in b2_left                      # the Remove itself is gone from b2's store
    # a new device of alice with no copy of b2's range anywhere but b2
    fresh = w.add_device("alice", a1)
    w.net.run()                                  # everyone learns the new device (chain), no history sync
    w.relay(a1.account).originals.clear()
    w.relay(a1.account).by_stream.clear()
    w.net.cut.add(frozenset((fresh.name, a1.name)))
    fresh._on_event(m, ("dev", a1.name))
    fresh._on_event(add, ("dev", b1.name))
    assert fresh.view(c)["messages"][0][5] == (("🔥", 1),)
    late = b2.send_text(c, "after compaction")       # cseq 3: fresh sees a gap 1..2
    w.net.run()
    v = fresh.view(c)
    assert v["messages"][0][5] == ()                  # N57: removal arrived in removed_tags
    assert b2.account in v["reads"]                   # N56: the max Read is in kept
    assert "after compaction" in texts(v)


def test_n61_n62_rights_matrix(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "real")
    w.settle()
    forged = b1.emit(c, {"k": "create", "mid": b"\x33" * 16, "nonce": b"\x00" * 16, "author": a1.account,
                         "content": "in alice's name", "reply_to": None, "ttl": None})
    ev = copy.deepcopy(m.ev)
    ev["actor"] = b1.account
    ev["body"]["op"] = {"k": "read", "upto": [0, 0, bytes(16), bytes(16)]}
    fake_read = SignedEvent.build(ev, a1.key)          # alice signs a read "by bob"
    b1._on_event(fake_read, ("dev", a1.name))
    v = converged(w, c)
    assert texts(v) == ["real"] and b1.account not in v["reads"]
