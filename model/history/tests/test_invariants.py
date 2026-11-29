"""Remaining N tests (N30–N33), invariants without their own scenario elsewhere,
and the coverage index: every N1–N66 and I1–I66 maps to a test that exists."""
import copy
import importlib
import inspect
import os
import random

import pytest
from hypothesis import given, settings, strategies as st

from conftest import converged, texts
from histmodel import cbor
from histmodel.crypto import dev_ref
from histmodel.dset import Chain
from histmodel.events import SignedEvent
from histmodel.rules import DAY, DRIFT, FIXED, HOUR, Q_MAX
from histmodel.world import World


def setup(w, a=2, b=1):
    A = w.account("alice", a)
    B = w.account("bob", b)
    c = w.conv(["alice", "bob"])
    w.settle()
    return A, B, c


# ---------------------------------------------------------------- N30–N33

def test_n30_i35_hlc_decreasing_in_stream_rejected(w):
    (a1, a2), (b1,), c = setup(w)
    e1 = b1.send_text(c, "1")
    ev = copy.deepcopy(e1.ev)
    ev.update(eid=b"\x44" * 16, dseq=e1.ev["dseq"] + 1, prev=e1.ehash, hlc=[e1.ev["hlc"][0] - 1000, 0])
    ev["body"].update(cseq=2, cprev=e1.ehash)
    ev["body"]["op"] = dict(ev["body"]["op"], mid=b"\x45" * 16, content="back in time")
    bad = SignedEvent.build(ev, b1.key)
    w.settle()
    a1._on_event(bad, ("dev", b1.name))
    assert "back in time" not in texts(a1.view(c))
    assert any(x[0] == "hlc decreased" for x in a1.alerts)


def test_n31_two_thousand_future_events(w):
    (a1, a2), (b1,), c = setup(w)
    a2.skew = 10 * DAY
    for _ in range(2 * Q_MAX):
        a2.emit(c, {"k": "read", "upto": [0, 0, bytes(16), bytes(16)]})
    b1.send_text(c, "ok")
    w.settle()
    assert len(b1.Q.get(a2.log, [])) <= Q_MAX and a2.log in b1.paused
    assert texts(b1.view(c)) == ["ok"]


def test_n32_clock_correction_only_from_own_devices(w):
    (a1, a2, a3), (b1,), c = (w.account("alice", 3), w.account("bob", 1), None)
    c = w.conv(["alice", "bob"])
    w.settle()
    a1.skew = -2 * HOUR                         # my clock is behind
    a2.send_text(c, "x")
    a3.send_text(c, "y")
    w.net.run()
    a1.clock_check()
    assert any(x[0] == "clock behind" for x in a1.alerts) and abs(a1.skew) < DRIFT
    # three foreign devices "ahead" in concert: only an alert, no correction
    w2 = World(seed=5, rules=w.rules)
    (x1,) = w2.account("me", 1)
    peers = [w2.account(f"p{i}", 1)[0] for i in range(3)]
    convs = [w2.conv(["me", f"p{i}"]) for i in range(3)]
    w2.settle()
    for p, cv in zip(peers, convs):
        p.skew = 2 * HOUR
        p.send_text(cv, "from the future")
    w2.net.run()
    x1.clock_check()
    assert x1.skew == 0 and any(a[0] == "others ahead of my clock" for a in x1.alerts)


def test_n33_remove_with_foreign_tag_ignored(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "m")
    w.settle()
    add = b1.react(c, m.op["mid"], "👍")
    w.settle()
    a1.emit(c, {"k": "react", "mid": m.op["mid"], "emoji": "👍", "add": False, "tags": [add.ev["eid"]]})
    a1.emit(c, {"k": "react", "mid": m.op["mid"], "emoji": "❤", "add": False, "tags": [add.ev["eid"]]})
    v = converged(w, c)
    assert v["messages"][0][5] == (("👍", 1),)


# ---------------------------------------------------------------- invariants

def test_i01_identical_messages_distinct(w):
    (a1, a2), (b1,), c = setup(w)
    a2.skew = a1.skew
    m1 = a1.send_text(c, "ок")
    m2 = a1.send_text(c, "ок")
    w.settle()
    a1.delete(c, m1.op["mid"])
    v = converged(w, c)
    assert texts(v) == ["ок"] and v["messages"][0][1] == m2.op["mid"]


def test_i06_seen_edit_always_wins(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "v1")
    w.settle()
    a2.skew = 3 * 60 * 1000                     # 3 min ahead: within DRIFT
    e = a2.edit(c, m.op["mid"], "future-ish")
    w.settle()
    a2.skew = 0
    a1.skew = -60 * 1000
    a1.edit(c, m.op["mid"], "later, saw it")    # lower HLC, but deps cover
    v = converged(w, c)
    assert texts(v) == ["later, saw it"] and v["messages"][0][4] is False


def test_i07_concurrent_edits_kept(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "v1")
    w.settle()
    w.net.cut.add(frozenset((a1.name, a2.name)))
    a1.edit(c, m.op["mid"], "A")
    a2.edit(c, m.op["mid"], "B")
    w.net.cut.clear()
    v = converged(w, c)
    assert v["messages"][0][4] is True


def test_i08_delete_beats_edit_and_react_any_order(w):
    for first in ("delete", "edit"):
        ww = World(seed=3, rules=w.rules)
        (a1, a2), (b1,), c = setup(ww)
        m = a1.send_text(c, "m")
        ww.settle()
        ww.net.cut.add(frozenset((a1.name, a2.name)))
        ww.net.cut.add(frozenset((a1.name, b1.name)))
        ww.net.cut.add(frozenset((a2.name, b1.name)))
        ops = [lambda: a1.delete(c, m.op["mid"]), lambda: a2.edit(c, m.op["mid"], "e"),
               lambda: b1.react(c, m.op["mid"], "👍")]
        for f in (ops if first == "delete" else ops[::-1]):
            f()
        ww.net.cut.clear()
        assert converged(ww, c)["messages"] == []


def test_i09_add_wins_over_unseen_remove(w):
    (a1, a2), (b1,), c = setup(w)
    m = b1.send_text(c, "m")
    w.settle()
    a1.react(c, m.op["mid"], "👍")
    w.settle()
    w.net.cut.add(frozenset((a1.name, a2.name)))
    a1.react(c, m.op["mid"], "👍", add=False)
    a2.react(c, m.op["mid"], "👍")              # concurrent add, not seen by the remove
    w.net.cut.clear()
    v = converged(w, c)
    assert v["messages"][0][5] == (("👍", 1),)


def test_i10_i65_own_hlc_strictly_increases(w):
    (a1, a2), (b1,), c = setup(w)
    seen = []
    for i in range(20):
        if i == 7:
            a1.skew -= 10 * DAY                  # clock jumps back
        if i == 12:
            a1.hlc = (a1.hlc[0], 65535)          # counter at its limit
        seen.append(tuple(a1.send_text(c, str(i)).ev["hlc"]))
    assert all(x < y for x, y in zip(seen, seen[1:]))
    a1._merge_hlc((a1.hlc[0], 65535))
    assert a1.hlc[1] <= 65535


def test_i11_future_not_folded_not_moving_clock(w):
    (a1, a2), (b1,), c = setup(w)
    before = b1.hlc
    a2.skew = 2 * DAY
    a2.send_text(c, "future")
    w.net.run()
    assert "future" not in texts(b1.view(c)) and b1.hlc[0] < a2.now()


def test_i12_read_monotone(w):
    (a1, a2), (b1,), c = setup(w)
    a1.send_text(c, "1")
    w.settle()
    b1.read_upto(c)
    hi = b1.view(c)["reads"][b1.account]
    b1.read_upto(c, key=(0, 0, bytes(16), bytes(16)))
    assert converged(w, c)["reads"][b1.account] == hi


def test_i13_every_field_under_signature(w):
    (a1, a2), (b1,), c = setup(w)
    e = a1.send_text(c, "x")
    for path in (["v"], ["eid"], ["actor"], ["dseq"], ["prev"], ["dset"], ["hlc"], ["body", "conv"],
                 ["body", "epoch"], ["body", "aud"], ["body", "cseq"], ["body", "cprev"],
                 ["body", "op", "content"], ["body", "op", "mid"]):
        ev = copy.deepcopy(e.ev)
        o = ev
        for k in path[:-1]:
            o = o[k]
        v = o[path[-1]]
        o[path[-1]] = (v + 1 if isinstance(v, int) else
                       [v[0] + 1, v[1]] if isinstance(v, list) else
                       ("O" if v == "S" else v + "!") if isinstance(v, str) else
                       bytes([v[0] ^ 1]) + v[1:])
        assert SignedEvent.parse(cbor.enc(ev), e.sig) is None, path


def test_i15_revoked_never_returns_random_ops():
    rng = random.Random(1)
    for trial in range(15):
        w = World(seed=trial, rules=FIXED)
        devs = w.account("alice", 4)
        w.settle()
        rec = w.accounts["alice"]["recovery"]
        gone = set()
        for _ in range(12):
            d = rng.choice(devs)
            x = rng.choice(devs)
            r = rng.random()
            if r < 0.3 and x is not d:
                d.propose_revoke(x.pk)
            elif r < 0.45:
                h = list(d.my_chain().state().pending)
                if h:
                    d.dset_op({"k": rng.choice(("cancel", "cosign")), "op": rng.choice(h)})
            elif r < 0.55:
                d.propose_revoke(x.pk, recovery=rec)
            elif r < 0.7:
                d.dset_op({"k": "add", "dev": rng.choice(list(gone) or [x.pk])})
            w.settle()
            s = devs[0].my_chain().state()
            assert not (set(s.revoked) & s.active)
            assert gone <= set(s.revoked)
            gone |= set(s.revoked)


def test_i20_migration_idempotent(w):
    from histmodel.legacy import import_hist, write_hist
    (a1, a2), (b1,), c = setup(w)
    write_hist(w, a1.account, c, dict(author=a1.account, at=5, text="old"))
    import_hist(a1, c)
    import_hist(a1, c)
    w.settle()
    import_hist(a2, c)
    v = converged(w, c, [a1, a2])
    assert texts(v) == ["old"]


def test_i23_compaction_waits_for_slowest_replica(w):
    (a1, a2), (b1,), c = setup(w)
    a1.send_text(c, "m")
    w.settle()
    w.net.cut.add(("down", a2.name))
    a1.ack()
    w.advance(60 * DAY)
    a1.ack()
    a1.compact()
    assert a1.log not in a1.compacted


def test_i25_relay_sees_no_plaintext(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "very private words")
    b1.send_text(c, "bob's private words")
    w.settle()
    r = w.relay(a1.account)
    blobs = [s[3] for log in r.segments.values() for s in log.values()] + list(r.originals.values())
    for b in blobs:
        assert b"private" not in b and m.op["mid"] not in b and a1.account not in b


def test_i26_delete_before_create_never_shows(w):
    (a1, a2), (b1,), c = setup(w)
    w.net.cut.add(frozenset((a1.name, b1.name)))
    m = a1.send_text(c, "m")
    d = a1.delete(c, m.op["mid"])
    w.net.cut.clear()
    w.net.pool = [p for p in w.net.pool if p[1] != b1.name]
    b1._on_event(d, ("dev", a1.name))
    assert texts(b1.view(c)) == []
    b1._on_event(m, ("dev", a1.name))
    assert texts(converged(w, c)) == []


def test_i27_author_fixed_actor_is_owner(w):
    (a1, a2), (b1,), c = setup(w)
    m = a1.send_text(c, "m")
    a2.edit(c, m.op["mid"], "edited on another device")
    v = converged(w, c)
    assert v["messages"][0][2] == a1.account


def test_i37_quarantine_does_not_change_result():
    finals = []
    for skew in (0, 2 * DAY):
        w = World(seed=2, rules=FIXED)
        (a1, a2), (b1,), c = setup(w)
        a2.skew = skew
        m = a2.send_text(c, "m")
        a2.edit(c, m.op["mid"], "m2")
        w.settle()
        w.advance(3 * DAY)
        w.settle()
        finals.append([x[3:6] for x in converged(w, c)["messages"]])
    assert finals[0] == finals[1]


def test_i53_old_data_does_not_lower_epoch(w):
    (a1, a2), (b1,), c = setup(w)
    old = a1.snapshot_blob()
    b1.delete_conv(c)
    w.settle()
    for cd in cbor.dec(old)["convs"]:
        for r, s in cd["events"]:
            a1._on_event(SignedEvent.parse(r, s), ("relay",))
    assert converged(w, c)["epoch"] == 1


def test_i57_removed_tags_survive_compaction_and_snapshot(w):
    (a1, a2), (b1,), c = setup(w)
    m = b1.send_text(c, "m")
    w.settle()
    a1.react(c, m.op["mid"], "❤")
    w.settle()
    a1.react(c, m.op["mid"], "❤", add=False)
    w.settle()
    for _ in range(2):
        for d in w.devices.values():
            d.ack()
        w.settle()
        w.advance(31 * DAY)
    for d in w.devices.values():
        d.compact()
    assert a1.convs[c].c_R
    cp = a1.checkpoint()
    fresh = w.add_device("alice", a1)
    fresh.load_snapshot(cp.op["snapshot"])
    assert fresh.convs[c].c_R == a1.convs[c].c_R


def test_i62_undo_boundary_same_on_all_replicas(wf):
    w = wf
    (a1, a2, a3), (b1,), c = (w.account("alice", 3), w.account("bob", 1), None)
    c = w.conv(["alice", "bob"])
    w.settle()
    ms = [a3.send_text(c, f"x{i}") for i in range(3)]
    w.settle()
    for _ in range(2):
        for d in w.devices.values():
            d.ack()
        w.settle()
        w.advance(31 * DAY)
    a1.compact()                                 # only a1 compacted
    a1.checkpoint()
    a3.send_text(c, "late")
    w.settle()
    rec = w.accounts["alice"]["recovery"]
    a1.propose_revoke(a3.pk, cutoff=[0, bytes(32)], recovery=rec)
    w.settle()
    w.settle()
    b = {d.name: d._undo_floor(a3.pk) for d in (a1, a2)}
    assert len(set(b.values())) == 1
    w.U.boundary[a3.pk] = b[a1.name]
    v1, v2 = a1.view(c), a2.view(c)
    assert v1 == v2


def test_i64_roster_rights_order_independent():
    results = set()
    for seed in range(6):
        w = World(seed=seed, rules=FIXED)
        (o1,), (adm,), (m1,) = w.account("owner", 1), w.account("admin", 1), w.account("member", 1)
        g = w.conv(["owner", "admin", "member"], group=True, owner="owner")
        w.settle()
        r1 = o1.emit(g, {"k": "roster", "version": 1, "prev": bytes(32), "owner": o1.account,
                         "members": [[o1.account, "owner"], [adm.account, "admin"], [m1.account, "member"]],
                         "cut": []})
        w.settle()
        x = m1.send_text(g, "member's message")
        y = m1.send_text(g, "deleted after demotion")
        w.settle()
        d1 = adm.delete(g, x.op["mid"], roster=r1.ehash)          # valid: admin in r1
        w.settle()
        cut = [[adm.pk, w.devices["owner1"].streams[(adm.pk, g, "S")]["have"][0]]]
        o1.emit(g, {"k": "roster", "version": 2, "prev": r1.ehash, "owner": o1.account,
                    "members": [[o1.account, "owner"], [adm.account, "member"], [m1.account, "member"]],
                    "cut": cut})
        adm.delete(g, y.op["mid"], roster=r1.ehash)                 # after the cut: invalid
        v = converged(w, g)
        results.add(tuple(texts(v)))
    assert results == {("deleted after demotion",)}


@settings(max_examples=200, deadline=None)
@given(st.recursive(st.none() | st.booleans() | st.integers(min_value=-2**63, max_value=2**64 - 1)
                    | st.binary(max_size=40) | st.text(max_size=20),
                    lambda ch: st.lists(ch, max_size=4) | st.dictionaries(st.text(max_size=6), ch, max_size=4),
                    max_leaves=12))
def test_cbor_canonical_roundtrip(x):
    b = cbor.enc(x)
    assert cbor.enc(cbor.dec(b)) == b


# ---------------------------------------------------------------- coverage index

COVER = {
    **{f"N{i}": n for i, n in [
        (1, "test_n01_future_hlc_quarantined_then_overtaken"), (2, "test_n02_tampered_segment_rejected_then_fetched"),
        (3, "test_n03_gap_not_skipped"), (4, "test_n04_replayed_segment_changes_nothing"),
        (5, "test_n05_n06_n07_moved_events_fail"), (6, "test_n05_n06_n07_moved_events_fail"),
        (7, "test_n05_n06_n07_moved_events_fail"), (8, "test_n08_ciphertext_substitution"),
        (9, "test_n09_revoked_device_later_event_rejected"), (10, "test_n10_revoked_cannot_return"),
        (11, "test_n11_fork_revocations_union_and_recovery_wins"), (12, "test_n12_equivocation_freezes_log"),
        (13, "test_n13_old_copy_merged_not_replacing"), (14, "test_n14_long_absent_device_does_not_resurrect"),
        (15, "test_n15_mid_collision"), (16, "test_n16_rights"), (17, "test_n17_read_far_future_clipped"),
        (18, "test_n18_strict_decoding_and_signature"), (19, "test_n19_restored_snapshot_does_not_reuse_dseq"),
        (20, "test_n20_crash_restart_converges"), (21, "test_n21_quarantine_limit"),
        (22, "test_n22_old_client_gets_no_ev_frames"), (23, "test_n23_n64_hist_import_same_mids"),
        (24, "test_n24_thief_cannot_revoke_all_at_once"), (25, "test_n25_dispute_blocks_repeats"),
        (26, "test_n26_n27_undo_after_cutoff"), (27, "test_n26_n27_undo_after_cutoff"),
        (28, "test_n28_old_epoch_event_not_applied"), (29, "test_n29_epoch_jump_rules"),
        (30, "test_n30_i35_hlc_decreasing_in_stream_rejected"), (31, "test_n31_two_thousand_future_events"),
        (32, "test_n32_clock_correction_only_from_own_devices"), (33, "test_n33_remove_with_foreign_tag_ignored"),
        (34, "test_n34_replayed_add_after_compaction"), (35, "test_n35_third_device_cannot_cancel"),
        (36, "test_n36_n37_stolen_device_cancels_then_is_powerless"),
        (37, "test_n36_n37_stolen_device_cancels_then_is_powerless"), (38, "test_n38_cutoff_below_floor_raised"),
        (39, "test_n38_cutoff_below_floor_raised"), (40, "test_n40_restored_conv_read_only"),
        (41, "test_n41_n48_verify_by_own_account_only"), (42, "test_n42_n47_peer_dseq_gaps_are_normal"),
        (43, "test_n43_cseq_gap_waits_and_requests"), (44, "test_n44_two_receipts_applied_once"),
        (45, "test_n45_order_independent_content"), (46, "test_n46_forwarding_rules"),
        (47, "test_n42_n47_peer_dseq_gaps_are_normal"), (48, "test_n41_n48_verify_by_own_account_only"),
        (49, "test_n49_concurrent_deleteconv_any_order"), (50, "test_n50_dependents_of_undone"),
        (51, "test_n51_cutoff_ehash_decides"), (52, "test_n52_equivocation_applies_neither_branch"),
        (53, "test_n53_relay_rollback_keeps_unverified"), (54, "test_n54_hist_cannot_resurrect_or_overwrite"),
        (55, "test_n55_backdated_hlc_does_not_shorten_window"), (56, "test_n56_n57_stream_checkpoint_complete"),
        (57, "test_n56_n57_stream_checkpoint_complete"), (58, "test_n58_new_device_from_snapshot_only"),
        (59, "test_n59_default_cutoff_uses_all_known_heads"), (60, "test_n60_confirm_without_proof_rejected"),
        (61, "test_n61_n62_rights_matrix"), (62, "test_n61_n62_rights_matrix"),
        (63, "test_n63_undo_deleteconv_returns_epoch_with_tombstones"), (64, "test_n23_n64_hist_import_same_mids"),
        (65, "test_n65_undo_clearforme_and_deleteconv"), (66, "test_n66_account_events_do_not_lose_state")]},
    **{f"I{i}": n for i, n in [
        (1, "test_i01_identical_messages_distinct"), (2, "test_random_fixed"), (3, "test_random_fixed"),
        (4, "test_n04_replayed_segment_changes_nothing"), (5, "test_random_fixed"),
        (6, "test_i06_seen_edit_always_wins"), (7, "test_i07_concurrent_edits_kept"),
        (8, "test_i08_delete_beats_edit_and_react_any_order"), (9, "test_i09_add_wins_over_unseen_remove"),
        (10, "test_i10_i65_own_hlc_strictly_increases"), (11, "test_i11_future_not_folded_not_moving_clock"),
        (12, "test_i12_read_monotone"), (13, "test_i13_every_field_under_signature"),
        (14, "test_n51_cutoff_ehash_decides"), (15, "test_i15_revoked_never_returns_random_ops"),
        (16, "test_n43_cseq_gap_waits_and_requests"), (17, "test_n02_tampered_segment_rejected_then_fetched"),
        (18, "test_n22_old_client_gets_no_ev_frames"), (19, "test_n22_old_client_gets_no_ev_frames"),
        (20, "test_i20_migration_idempotent"), (21, "test_n13_old_copy_merged_not_replacing"),
        (22, "test_compaction_does_not_change_view"), (23, "test_i23_compaction_waits_for_slowest_replica"),
        (24, "test_n20_crash_restart_converges"), (25, "test_i25_relay_sees_no_plaintext"),
        (26, "test_i26_delete_before_create_never_shows"), (27, "test_i27_author_fixed_actor_is_owner"),
        (28, "test_n12_equivocation_freezes_log"), (29, "test_n23_n64_hist_import_same_mids"),
        (30, "test_n19_restored_snapshot_does_not_reuse_dseq"), (31, "test_random_fixed"),
        (32, "test_n24_thief_cannot_revoke_all_at_once"), (33, "test_n50_dependents_of_undone"),
        (34, "test_n29_epoch_jump_rules"), (35, "test_n30_i35_hlc_decreasing_in_stream_rejected"),
        (36, "test_n34_replayed_add_after_compaction"), (37, "test_i37_quarantine_does_not_change_result"),
        (38, "test_n35_third_device_cannot_cancel"), (39, "test_n36_n37_stolen_device_cancels_then_is_powerless"),
        (40, "test_n38_cutoff_below_floor_raised"), (41, "test_n40_restored_conv_read_only"),
        (42, "test_n26_n27_undo_after_cutoff"), (43, "test_n58_new_device_from_snapshot_only"),
        (44, "test_n42_n47_peer_dseq_gaps_are_normal"), (45, "test_n45_order_independent_content"),
        (46, "test_n46_forwarding_rules"), (47, "test_n43_cseq_gap_waits_and_requests"),
        (48, "test_n41_n48_verify_by_own_account_only"), (49, "test_n49_concurrent_deleteconv_any_order"),
        (50, "test_n50_dependents_of_undone"), (51, "test_n51_cutoff_ehash_decides"),
        (52, "test_n52_equivocation_applies_neither_branch"), (53, "test_i53_old_data_does_not_lower_epoch"),
        (54, "test_n54_hist_cannot_resurrect_or_overwrite"), (55, "test_n55_backdated_hlc_does_not_shorten_window"),
        (56, "test_n56_n57_stream_checkpoint_complete"), (57, "test_i57_removed_tags_survive_compaction_and_snapshot"),
        (58, "test_n58_new_device_from_snapshot_only"), (59, "test_n59_default_cutoff_uses_all_known_heads"),
        (60, "test_question_b_backdated_request_rev6_hole"), (61, "test_n61_n62_rights_matrix"),
        (62, "test_i62_undo_boundary_same_on_all_replicas"), (63, "test_n63_undo_deleteconv_returns_epoch_with_tombstones"),
        (64, "test_i64_roster_rights_order_independent"), (65, "test_i10_i65_own_hlc_strictly_increases"),
        (66, "test_n66_account_events_do_not_lose_state")]},
}


def test_coverage_index_complete():
    here = os.path.dirname(__file__)
    names = set()
    for f in os.listdir(here):
        if f.startswith("test_") and f.endswith(".py"):
            mod = importlib.import_module(f[:-3])
            names |= {n for n, o in inspect.getmembers(mod) if inspect.isfunction(o) and n.startswith("test_")}
    assert {f"N{i}" for i in range(1, 67)} | {f"I{i}" for i in range(1, 67)} == set(COVER)
    missing = {k: v for k, v in COVER.items() if v not in names}
    assert not missing, missing
