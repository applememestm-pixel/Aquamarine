import pytest

from histmodel.rules import REV7
from histmodel.world import World


def setup_world():
    w = World(seed=317, rules=REV7)
    a1, a2 = w.account('alice', 2)
    (b1,) = w.account('bob', 1)
    c = w.conv(['alice', 'bob'])
    w.settle()
    return w, a1, b1, c


def test_snapshot_after_delete_omits_remote_plaintext():
    w, a1, b1, c = setup_world()
    message = b1.send_text(c, 'snapshot-secret')
    w.settle()
    b1.edit(c, message.op['mid'], 'edited-snapshot-secret')
    w.settle()
    b1.delete(c, message.op['mid'])
    w.settle()
    cp = a1.checkpoint()
    fresh = w.add_device('alice', a1)
    fresh.load_snapshot(cp.op['snapshot'])
    contents = [e.op.get('content') for e in fresh.convs[c].events.values()]
    assert 'snapshot-secret' not in contents
    assert 'edited-snapshot-secret' not in contents
    assert any(e.op['k'] == 'delete' for e in fresh.convs[c].events.values())


def test_unprivileged_delete_cannot_remove_text_from_snapshot():
    w, a1, b1, c = setup_world()
    message = b1.send_text(c, 'still-visible')
    w.settle()
    a1.delete(c, message.op['mid'])
    w.settle()
    cp = a1.checkpoint()
    fresh = w.add_device('alice', a1)
    fresh.load_snapshot(cp.op['snapshot'])
    assert any(e.op.get('content') == 'still-visible' for e in fresh.convs[c].events.values())


@pytest.mark.xfail(strict=True, reason='old snapshot access has no authorization boundary')
def test_device_added_after_delete_cannot_read_old_snapshot():
    w, a1, b1, c = setup_world()
    message = b1.send_text(c, 'old-snapshot-secret')
    w.settle()
    cp = a1.checkpoint()
    b1.delete(c, message.op['mid'])
    w.settle()
    fresh = w.add_device('alice', a1)
    fresh.load_snapshot(cp.op['snapshot'])
    assert all(e.op.get('content') != 'old-snapshot-secret' for e in fresh.convs[c].events.values())
