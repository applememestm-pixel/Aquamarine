"""Random runs compared with the reference fold (I2–I5, I22, I33, I37, I45, I49,
I56, I58, I62 and the convergence requirement).

Each seed: several accounts and devices act at random in a 1:1 chat and a group;
the network reorders, duplicates and partitions; time jumps; devices ack,
compact, checkpoint, crash and restart, a new device joins from a snapshot, and
a device may be revoked by the recovery key. In the end every active replica
must equal the oracle for its account, and devices of one account must agree.

Run more seeds: HISTMODEL_SEEDS=2000 pytest tests/test_random.py
"""
import copy
import os

import pytest

from conftest import converged
from histmodel.device import ConvNotVerified
from histmodel.rules import DAY, FIXED, HOUR, REV6
from histmodel.world import World

N = int(os.environ.get("HISTMODEL_SEEDS", "60"))


def run(seed, rules, steps=70, compact=True, revoke=True, crash=True, snapshot=True, check=True):
    w = World(seed=seed, rules=rules, dup=0.15)
    rng = w.rng
    A = w.account("alice", 3)
    B = w.account("bob", 2)
    C = w.account("carol", 1)
    dm = w.conv(["alice", "bob"])
    grp = w.conv(["alice", "bob", "carol"], group=True)
    w.settle()
    convs = {dm: A + B, grp: A + B + C}
    revoked = set()
    compacted_once = False

    def mine(d, c):
        return [m for m in d.view(c)["messages"] if m[2] == d.account]

    for step in range(steps):
        c = rng.choice(list(convs))
        devs = [d for d in convs[c] if d.pk not in revoked or rng.random() < 0.3]
        d = rng.choice(devs)
        r = rng.random()
        try:
            if r < 0.30:
                d.send_text(c, f"{d.name}-{step}")
            elif r < 0.42 and mine(d, c):
                d.edit(c, rng.choice(mine(d, c))[1], f"edit-{step}")
            elif r < 0.50 and mine(d, c):
                d.delete(c, rng.choice(mine(d, c))[1])
            elif r < 0.54 and d.view(c)["messages"]:
                d.delete(c, rng.choice(d.view(c)["messages"])[1], scope="M")
            elif r < 0.66 and d.view(c)["messages"]:
                d.react(c, rng.choice(d.view(c)["messages"])[1], rng.choice("👍❤"), add=rng.random() < 0.7)
            elif r < 0.72:
                d.read_upto(c, kind=rng.choice(("read", "deliver")))
            elif r < 0.75 and c == dm:
                d.delete_conv(c)
            elif r < 0.77:
                d.clear_for_me(c)
            elif r < 0.85:
                for _ in range(rng.randint(1, 30)):
                    if not w.net.step():
                        break
            elif r < 0.89:
                a, b = rng.sample(list(w.devices), 2)
                link = frozenset((a, b))
                (w.net.cut.discard if link in w.net.cut else w.net.cut.add)(link)
            elif r < 0.92:
                w.advance(rng.choice((HOUR, DAY, 10 * DAY)))
                for x in w.devices.values():
                    if x.pk not in revoked:
                        x.ack()
            elif r < 0.94 and compact and not revoked:
                w.advance(31 * DAY)
                w.net.cut.clear()
                w.settle()
                for x in w.devices.values():
                    x.ack()
                w.settle()
                for x in w.devices.values():
                    x.compact()
                compacted_once = True
            elif r < 0.96 and crash:
                victim = rng.choice([x for x in w.devices.values() if x.pk not in revoked])
                w.net.run()
                saved = {k: copy.deepcopy(v) for k, v in victim.__dict__.items() if k not in ("w", "key")}
                victim.send_text(dm if victim in convs[dm] else grp, "lost in the crash?")
                victim.__dict__.update(saved)
                victim.startup()
            elif r < 0.97 and revoke and not revoked and not compacted_once:
                x = rng.choice(A[1:])
                rec = w.accounts["alice"]["recovery"]
                w.net.cut.clear()
                w.settle()
                A[0].propose_revoke(x.pk, recovery=rec)
                revoked.add(x.pk)
        except ConvNotVerified:
            pass
    w.net.cut.clear()
    w.settle()
    for x in w.devices.values():
        x.tick()
    w.settle()
    if snapshot:
        cp = A[0].checkpoint()
        fresh = w.add_device("alice", A[0])
        fresh.load_snapshot(cp.op["snapshot"])
        w.settle()
    w.convs_ = list(convs)
    if not check:
        return w
    for c in convs:
        converged(w, c)
        by_acc = {}
        for x in w.devices.values():
            if c in x.convs and x.pk in w.U.chains[x.account].state().active:
                by_acc.setdefault(x.account, []).append(x.view(c))
        for views in by_acc.values():
            assert all(v == views[0] for v in views)
    return w


@pytest.mark.parametrize("seed", range(N))
def test_random_fixed(seed):
    run(seed, FIXED)


@pytest.mark.parametrize("seed", range(N // 3))
def test_random_rev6(seed):
    """Revision 6 as written. Divergence here is reported as a finding, not hidden."""
    try:
        run(seed, REV6)
    except AssertionError as e:
        pytest.xfail(f"rev6 diverges (see findings F2/F3/F4): {str(e)[:120]}")
