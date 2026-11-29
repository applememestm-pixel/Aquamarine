"""Device set and revocation: N11, N24–N27, N35–N39, N50–N52, N59, N60; question B."""
import copy

import pytest

from conftest import converged, texts
from histmodel.dset import Chain, DsetOp, next_op
from histmodel.events import SignedEvent
from histmodel.rules import DAY, FIXED, HOUR, REV6
from histmodel.world import World


def acct(w, n=3, peers=True):
    A = w.account("alice", n)
    c = None
    if peers:
        w.account("bob", 1)
        c = w.conv(["alice", "bob"])
    w.settle()
    return A, c


def st(d):
    return d.my_chain().state()


def test_n11_fork_revocations_union_and_recovery_wins(w):
    (a1, a2, a3), c = acct(w)
    base = a1.my_chain().heads()
    rec = w.accounts["alice"]["recovery"]
    # two concurrent branches from the same head
    a1.dset_op({"k": "revoke", "dev": a3.pk, "cutoff": [0, bytes(32)], "mode": "imm"}, kind="rec", key=rec,
               prev=base)
    a2.dset_op({"k": "add", "dev": b"\x09" * 32}, prev=base)
    w.settle()
    for d in (a1, a2):
        s = st(d)
        assert a3.pk in s.revoked            # revocations of every branch
        assert b"\x09" * 32 not in s.active  # Add of the non-canonical branch dropped
        assert s.lost                         # the discarded branch is recorded (Р4)


def test_n11b_honest_concurrent_adds_suspend_both(w):
    """Finding F6: two honest devices adding at once fork the chain and both lose authority."""
    (a1, a2, a3), c = acct(w)
    base = a1.my_chain().heads()
    a1.dset_op({"k": "add", "dev": b"\x07" * 32}, prev=base)
    a2.dset_op({"k": "add", "dev": b"\x08" * 32}, prev=base)
    w.settle()
    s = st(a3)
    assert a1.pk in s.suspended and a2.pk in s.suspended


def test_n24_thief_cannot_revoke_all_at_once(w):
    (a1, a2, a3), c = acct(w)
    thief = a1
    thief.propose_revoke(a2.pk)
    thief.propose_revoke(a3.pk)
    thief.dset_op({"k": "confirm", "op": [h for h, p in st(thief).pending.items()][0],
                   "cutoff": [0, bytes(32)], "evidence": []})
    w.settle()
    s = st(a2)
    assert a2.pk in s.active and a3.pk in s.active
    assert len(s.pending) == 1                # one pending request per requester


def test_n25_dispute_blocks_repeats(w):
    (a1, a2, a3), c = acct(w)
    op = a1.propose_revoke(a2.pk)
    a2.dset_op({"k": "cancel", "op": op.head})
    w.settle()
    s = st(a3)
    assert {a1.pk, a2.pk} <= s.suspended and a2.pk in s.active
    a1.propose_revoke(a2.pk)                  # repeat while suspended
    w.settle()
    assert a2.pk in st(a3).active and not st(a3).pending


def test_n35_third_device_cannot_cancel(w):
    (a1, a2, a3), c = acct(w)
    op = a1.propose_revoke(a2.pk)
    a3.dset_op({"k": "cancel", "op": op.head})
    w.settle()
    assert op.head in st(a1).pending


def test_n36_n37_stolen_device_cancels_then_is_powerless(w):
    (a1, a2, a3), c = acct(w)
    op = a1.propose_revoke(a2.pk)             # honest a1 revokes stolen a2
    a2.dset_op({"k": "cancel", "op": op.head})
    w.settle()
    a2.dset_op({"k": "add", "dev": b"\x05" * 32})   # N37: suspended signs Add
    w.settle()
    s = st(a3)
    assert b"\x05" * 32 not in s.active and a2.pk in s.suspended
    rec = w.accounts["alice"]["recovery"]
    a3.propose_revoke(a2.pk, recovery=rec)
    w.settle()
    s = st(a3)
    assert a2.pk in s.revoked and a1.pk not in s.suspended


def test_quorum_needs_four_devices(w):
    (a1, a2, a3), c = acct(w)
    op = a1.propose_revoke(a2.pk)
    a2.dset_op({"k": "cancel", "op": op.head})
    w.settle()
    # only a3 is outside the dispute: its revoke is a pending request, no second outsider to cosign
    a3.propose_revoke(a2.pk)
    w.settle()
    assert a2.pk in st(a1).active


def test_owner_scenario_mutual_revokes_cosign_recovery_old_copy(w):
    """A revokes B, B revokes A, C confirms revoke of A, recovery resolves, an old chain copy arrives."""
    (a1, a2, a3), c = acct(w)
    old_ops = list(a1.my_chain().ops.values())
    r1 = a1.propose_revoke(a2.pk)
    r2 = a2.propose_revoke(a1.pk)             # acts as the second request? no: different target
    a1.dset_op({"k": "cancel", "op": r2.head})
    a2.dset_op({"k": "cancel", "op": r1.head})
    a3.dset_op({"k": "cosign", "op": r2.head})   # frozen request of a participant
    rec = w.accounts["alice"]["recovery"]
    a3.propose_revoke(a2.pk, recovery=rec)
    for o in old_ops:
        a3.my_chain().add(o)
    w.settle()
    states = {d.name: (frozenset(st(d).active), frozenset(st(d).revoked)) for d in (a1, a3)}
    assert len(set(states.values())) == 1
    s = st(a3)
    assert a2.pk in s.revoked and a1.pk in s.active


@pytest.mark.parametrize("order", range(6))
def test_dset_fold_is_order_independent(order):
    w = World(seed=order, rules=FIXED)
    (a1, a2, a3), c = acct(w)
    r1 = a1.propose_revoke(a2.pk)
    a2.dset_op({"k": "cancel", "op": r1.head})
    rec = w.accounts["alice"]["recovery"]
    a3.dset_op({"k": "resolve", "dispute": r1.head}, kind="rec", key=rec)
    ops = list(a1.my_chain().ops.values())
    import random
    random.Random(order).shuffle(ops)
    ch = Chain(a1.account, FIXED)
    for o in ops:
        ch.add(o)
    assert ch.state() == a1.my_chain().state()


def test_n26_n27_undo_after_cutoff(w):
    (a1, a2, a3), c = acct(w)
    b1 = w.devices["bob1"]
    b1.send_text(c, "kept")
    w.settle()
    victim = [a1.send_text(c, f"v{i}") for i in range(3)]
    w.settle()
    cut = list(a1.applied.get(a2.log, (0, bytes(32))))
    for m in victim:
        a2.delete(c, m.op["mid"])             # N26: deleted after the chosen date
    spam = a2.send_text(c, "created after cutoff")   # N27
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=cut, recovery=rec)
    w.settle()
    v = converged(w, c)
    assert set(texts(v)) == {"kept", "v0", "v1", "v2"}


def test_n38_cutoff_below_floor_raised(w):
    """Undo boundary = max(cutoff, compacted) — compacted events stay."""
    (a1, a2), c = acct(w, n=2)
    m = a1.send_text(c, "m")
    w.settle()
    a2.delete(c, m.op["mid"])
    w.settle()
    for d in (a1, a2):
        d.ack()
    w.settle()
    w.advance(31 * DAY)
    for d in w.devices.values():
        d.ack()
    w.settle()
    for d in (a1, a2):
        d.compact()
        d.checkpoint()
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=[0, bytes(32)], recovery=rec)
    w.settle()
    w.U.boundary[a2.pk] = a1._undo_floor(a2.pk)
    v = converged(w, c, [a1])
    assert v["messages"] == []                 # N39: compacted deletion is irreversible


def test_n50_dependents_of_undone(w):
    (a1, a2, a3), c = acct(w)
    b1 = w.devices["bob1"]
    w.settle()
    cut = list(a1.applied.get(a2.log, (0, bytes(32))))
    m = a2.send_text(c, "from X")              # X = a2
    w.settle()
    b1.react(c, m.op["mid"], "❤")
    reply = b1.send_text(c, "reply", reply_to=m.op["mid"])
    x_edit = a1.send_text(c, "mine")
    w.settle()
    a2.edit(c, x_edit.op["mid"], "X edits mine")   # X is the same account: may edit
    w.settle()
    a3.edit(c, x_edit.op["mid"], "my edit over X's")
    other = a1.send_text(c, "deleted by X")
    w.settle()
    a2.delete(c, other.op["mid"])
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=cut, recovery=rec)
    v = converged(w, c)
    t = texts(v)
    assert "from X" not in t and "reply" in t        # reply stays, quoted message gone
    assert "my edit over X's" in t                   # Р3: my edit survives
    assert "deleted by X" in t                       # deletion undone


def test_n51_cutoff_ehash_decides(w):
    (a1, a2), c = acct(w, n=2)
    e1 = a2.send_text(c, "1")
    w.settle()
    # a2's real chain vs a forged twin of the same dseq known to a1 only
    ev = copy.deepcopy(e1.ev)
    ev["body"]["op"]["content"] = "twin"
    twin = SignedEvent.build(ev, a2.key)
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=[1, e1.ehash], recovery=rec)
    b1 = w.devices["bob1"]
    b1._on_event(twin, ("dev", a2.name))
    v = converged(w, c)
    assert texts(v) == ["1"]


def test_n52_equivocation_applies_neither_branch(w):
    (a1, a2), c = acct(w, n=2)
    b1 = w.devices["bob1"]
    base = a2.send_text(c, "base")
    w.settle()
    w.net.cut.add(frozenset((a2.name, b1.name)))
    e = a2.send_text(c, "branch A")
    ev = copy.deepcopy(e.ev)
    ev["body"]["op"]["content"] = "branch B"
    twin = SignedEvent.build(ev, a2.key)
    b1._on_event(twin, ("dev", a2.name))
    w.net.cut.clear()
    w.settle()
    assert (a2.pk, c, "S") in b1.frozen
    assert texts(b1.view(c)) in (["base", "branch B"], ["base"])  # the first to arrive got applied
    # the second never applies; frozen stream gets nothing more
    a2.send_text(c, "after")
    w.settle()
    assert "after" not in texts(b1.view(c))


def test_n59_default_cutoff_uses_all_known_heads(w):
    (a1, a2, a3), c = acct(w)
    w.net.cut.add(frozenset((a2.name, a1.name)))
    for i in range(5):
        a2.send_text(c, f"x{i}")
    w.net.run()
    a3.ack()
    w.net.run()
    a1_view = a1.applied.get(a2.log, (0,))[0]
    cut = a1.default_cutoff(a2.pk)
    assert cut[0] >= a3.applied[a2.log][0] > a1_view - 0


def _revoke_with_evidence(w, backdate):
    (a1, a2), c = acct(w, n=2)
    thief, victim = a1, a2
    hlc = (w.T - (49 * HOUR if backdate else 0), 0)
    op = next_op(thief.my_chain(), {"k": "revoke", "dev": victim.pk, "cutoff": [0, bytes(32)], "mode": "pend"},
                 thief.key, hlc=hlc)
    thief.submit_op(op)
    w.settle()
    e = victim.send_text(c, "victim keeps chatting")   # honest X sees the request (dset includes it)
    w.settle()
    conf = next_op(thief.my_chain(), {"k": "confirm", "op": op.head, "cutoff": [0, bytes(32)],
                                      "evidence": [[e.raw, e.sig]]}, thief.key, hlc=thief._tick_hlc())
    thief.submit_op(conf)
    w.settle()
    return victim.pk in st(thief).revoked


def test_n60_confirm_without_proof_rejected(w):
    (a1, a2), c = acct(w, n=2)
    op = a1.propose_revoke(a2.pk)
    a1.dset_op({"k": "confirm", "op": op.head, "cutoff": [0, bytes(32)], "evidence": []})
    w.settle()
    assert a2.pk in st(a1).active


def test_question_b_backdated_request_rev6_hole():
    """Finding F1: under rev6 the thief backdates its own request by 49 h; one ordinary event of
    the honest victim then 'proves' 48 hours and the victim is revoked at once."""
    assert _revoke_with_evidence(World(seed=1, rules=REV6), backdate=True) is True
    assert _revoke_with_evidence(World(seed=1, rules=FIXED), backdate=True) is False
    assert _revoke_with_evidence(World(seed=2, rules=FIXED), backdate=False) is False
