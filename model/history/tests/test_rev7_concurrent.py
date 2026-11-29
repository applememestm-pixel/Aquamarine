from histmodel.rules import REV7
from histmodel.world import World
from test_random import run
import pytest


def test_concurrent_adds_preserve_existing_devices():
    w = World(seed=415, rules=REV7)
    a, b, c = w.account('alice', 3)
    w.settle()
    heads = a.my_chain().heads()
    a.dset_op({'k': 'add', 'dev': b'\x07' * 32}, prev=heads)
    b.dset_op({'k': 'add', 'dev': b'\x08' * 32}, prev=heads)
    w.settle()
    state = c.my_chain().state()
    assert all(state.authorized(d.pk) for d in (a, b, c))
    assert set(state.pending_adds.values()) == {b'\x07' * 32, b'\x08' * 32}
    assert not ({b'\x07' * 32, b'\x08' * 32} & state.active)


@pytest.mark.parametrize('seed', range(100))
def test_rev7_random_convergence(seed):
    run(seed, REV7)
