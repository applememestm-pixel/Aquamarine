"""Compaction and snapshots (N34, N55, N58, N66; question A), trash for others'
deletions (question C), old clients (N22, N23, N54, N64)."""
import pytest

from conftest import converged, texts
from histmodel.legacy import assign_mids, import_hist, legacy_mid, write_hist
from histmodel.rules import DAY, FIXED, REV6
from histmodel.world import World


def setup(w, a=2, b=1):
    A = w.account("alice", a)
    B = w.account("bob", b)
    c = w.conv(["alice", "bob"])
    w.settle()
    return A, B, c


def age_all(w, days):
    for d in w.devices.values():
        d.ack()
    w.settle()
    w.advance(days * DAY)
    for d in w.devices.values():
        d.ack()
    w.settle()


def busy(w, c, a1, a2, b1):
    ms = [b1.send_text(c, f"b{i}") for i in range(4)] + [a1.send_text(c, f"a{i}") for i in range(3)]
    w.settle()
    a2.edit(c, ms[4].op["mid"], "a0 edited")
    b1.react(c, ms[0].op["mid"], "👍")
    a1.react(c, ms[0].op["mid"], "👍")
    w.settle()
    a1.react(c, ms[0].op["mid"], "👍", add=False)
    b1.delete(c, ms[1].op["mid"])
    a1.delete(c, ms[2].op["mid"], scope="M")
    b1.read_upto(c)
    a2.read_upto(c, kind="deliver")
    w.settle()
    return ms


def test_compaction_does_not_change_view(w):
    (a1, a2), (b1,), c = setup(w)
    busy(w, c, a1, a2, b1)
    before = {d.name: d.view(c) for d in w.devices.values()}
    age_all(w, 31)
    for d in w.devices.values():
        d.compact()
    after = {d.name: d.view(c) for d in w.devices.values()}
    assert before == after
    assert all(d.compacted for d in w.devices.values())
    n_before = sum(1 for e in w.U.events.values() if e.is_conv and e.body["conv"] == c)
    assert len(a1.convs[c].events) < n_before
    converged(w, c)


def test_n34_replayed_add_after_compaction(w):
    (a1, a2), (b1,), c = setup(w)
    m = b1.send_text(c, "m")
    w.settle()
    add = a1.react(c, m.op["mid"], "❤")
    w.settle()
    a1.react(c, m.op["mid"], "❤", add=False)
    w.settle()
    age_all(w, 31)
    for d in w.devices.values():
        d.compact()
    for d in (a2, b1):
        d.convs[c].events.pop(add.ehash, None)
        d._store(d.convs[c], add)                 # the old Add comes back from somewhere
    assert all(m_[5] == () for m_ in b1.view(c)["messages"])
    assert all(m_[5] == () for m_ in a2.view(c)["messages"])


def test_n55_backdated_hlc_does_not_shorten_window(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "m")
    w.settle()
    age_all(w, 0)
    a2.skew = -40 * DAY                            # X stamps its deletion 40 days in the past
    d = a2.delete(c, m.op["mid"])
    a2.skew = 0
    age_all(w, 1)
    for dev in w.devices.values():
        dev.compact()
    assert d.ehash in a1.convs[c].events           # not compacted: its age counts from full_at
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a2.pk, cutoff=[d.ev["dseq"] - 1, a1.log_store[a2.log][d.ev["dseq"] - 1].ehash],
                      recovery=rec)
    v = converged(w, c, [a1])
    assert texts(v) == ["m"]                        # still undoable


@pytest.mark.parametrize("variant", ["local_behind_then_fixed", "local_ahead", "server_ahead", "rollback"])
def test_question_a_clocks_cannot_speed_up_compaction(variant):
    # rev6 is also safe: a clock more than DRIFT behind quarantines the Acks of my own devices,
    # so full_at is never written with it; the fixed rule does not rely on that side effect.
    for rules, early_allowed in ((REV6, False), (FIXED, False)):
        w = World(seed=11, rules=rules)
        (a1, a2), (b1,), c = setup(w)
        m = a1.send_text(c, "m")
        w.settle()
        if variant == "local_behind_then_fixed":
            a1.skew = -20 * DAY
        elif variant == "local_ahead":
            a1.skew = 25 * DAY
        elif variant == "server_ahead":
            w.server_skew = 25 * DAY
        age_all(w, 0)                               # full replication recorded now
        if variant == "local_behind_then_fixed":
            a1.skew = 0
        if variant == "rollback":
            a1.skew = -5 * DAY
        w.advance(12 * DAY)                         # only 12 real days
        a1.compact()
        compacted = a1.compacted.get(a1.log, (0,))[0] > 0
        assert compacted == early_allowed, (rules, variant)


def test_n58_new_device_from_snapshot_only(w):
    (a1, a2), (b1,), c = setup(w)
    busy(w, c, a1, a2, b1)
    age_all(w, 31)
    for d in w.devices.values():
        d.compact()
    cp = a1.checkpoint()
    for log in list(w.relay(a1.account).segments):
        w.relay(a1.account).delete_upto(log, a1.applied.get(log, (0,))[0])
    fresh = w.add_device("alice", a1)
    fresh.load_snapshot(cp.op["snapshot"])
    assert fresh.view(c) == a1.view(c)
    converged(w, c)


def test_n66_account_events_do_not_lose_state(w):
    (a1, a2), (b1,), c = setup(w)
    busy(w, c, a1, a2, b1)
    for d in (a1, a2):
        d.checkpoint()
    age_all(w, 31)
    for d in w.devices.values():
        d.compact()
    for d in (a1, a2):
        d.checkpoint()
    converged(w, c)


def test_question_c_trash_leaks_into_new_device_snapshot(w):
    """Finding F5: the snapshot carries the trash, so a device added AFTER a peer deleted a
    message for everyone receives that message's text."""
    (a1, a2), (b1,), c = setup(w)
    m = b1.send_text(c, "secret, deleted by bob")
    w.settle()
    b1.delete(c, m.op["mid"])
    w.settle()
    cp = a1.checkpoint()
    fresh = w.add_device("alice", a1)
    fresh.load_snapshot(cp.op["snapshot"])
    leaked = any(e.op.get("content") == "secret, deleted by bob" for e in fresh.convs[c].events.values())
    assert leaked                                   # not displayed, but stored on the new device
    assert texts(fresh.view(c)) == []


def test_question_c_trash_bounded_only_while_replicas_ack(w):
    """Finding F5b: a silent replica keeps every deleted message of others in the trash."""
    (a1, a2), (b1,), c = setup(w)
    w.net.cut.add(("down", a2.name))
    for i in range(20):
        m = b1.send_text(c, f"x{i}")
        b1.delete(c, m.op["mid"])
    w.net.run()
    w.advance(200 * DAY)
    a1.ack()
    a1.compact()
    held = sum(1 for e in a1.convs[c].events.values() if e.op["k"] == "create")
    assert held == 20


def test_question_c_everyone_vs_me_do_not_conflict(w):
    (a1, a2), (b1,), c = setup(w)
    m = b1.send_text(c, "m")
    w.settle()
    a1.delete(c, m.op["mid"], scope="M")
    b1.delete(c, m.op["mid"])
    w.settle()
    v = converged(w, c)
    assert v["messages"] == []
    assert w.oracle(c, "bob")["messages"] == []


def test_n22_old_client_gets_no_ev_frames(w):
    w.account("alice", 1)
    olds = w.account("bob", 2, ev1=False)
    c = w.conv(["alice", "bob"])
    w.settle()
    a1 = w.devices["alice1"]
    a1.send_text(c, "hello old")
    w.settle()
    old = [d for d in olds if not d.ev1][0]
    assert old.convs[c].events == {}
    assert w.legacy_inbox[old.name][0]["text"] == "hello old"


def test_n23_n64_hist_import_same_mids(w):
    (a1, a2), (b1,), c = setup(w)
    rows = [dict(author=a1.account, at=1000, text="same"), dict(author=a1.account, at=1000, text="same"),
            dict(author=a1.account, at=2000, text="other")]
    for r in rows:
        write_hist(w, a1.account, c, r)
    full = assign_mids(c, w.hist[(a1.account, c)], rows)
    partial = assign_mids(c, w.hist[(a1.account, c)], rows[:1])
    assert [m for m, _ in full] == [m for m, _ in partial]
    import_hist(a1, c, rows)
    import_hist(a2, c, rows[:1])
    v = converged(w, c, [a1, a2])
    assert sorted(texts(v)) == ["other", "same", "same"]


def test_n54_hist_cannot_resurrect_or_overwrite(w):
    (a1, a2), (b1,), c = setup(w)
    write_hist(w, a1.account, c, dict(author=a1.account, at=1000, text="old msg"))
    import_hist(a1, c)
    w.settle()
    mid = legacy_mid(c, a1.account, 1000, "old msg", 0)
    a1.edit(c, mid, "signed edit")
    w.settle()
    a1.delete(c, mid)
    w.settle()
    # the old device's page still holds the message (it never saw the deletion) and a stale edit
    write_hist(w, a1.account, c, dict(author=a1.account, at=3000, text="stale edit",
                                      edit_of=(a1.account, 1000, "old msg")))
    import_hist(a2, c)
    v = converged(w, c, [a1, a2])
    assert v["messages"] == []
