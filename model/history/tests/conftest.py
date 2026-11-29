import os
import sys

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from histmodel.oracle import view as oracle_view  # noqa: E402
from histmodel.rules import FIXED, REV6  # noqa: E402
from histmodel.world import World  # noqa: E402


def converged(w, conv, devices=None):
    """Every replica sees exactly what the reference fold says for its account."""
    w.settle()
    def active(d):
        ch = w.U.chains.get(d.account)
        return ch is None or d.pk in ch.state().active
    devs = devices or [d for d in w.devices.values() if conv in d.convs and active(d)]
    for d in devs:
        got = d.view(conv)
        want = oracle_view(w.U, conv, d.account, w.rules)
        assert got == want, f"{d.name} diverged from the oracle:\n got  {got}\n want {want}"
    return devs[0].view(conv) if devs else None


def texts(view):
    return [m[3] for m in view["messages"]]


@pytest.fixture(params=["rev6", "fixed"])
def rules(request):
    return REV6 if request.param == "rev6" else FIXED


@pytest.fixture
def w(rules):
    return World(seed=hash(os.environ.get("PYTEST_CURRENT_TEST", "")) & 0xFFFF, rules=rules)


@pytest.fixture
def wf():
    """World with the rules proposed for revision 7."""
    return World(seed=7, rules=FIXED)


@pytest.fixture
def w6():
    """World with revision 6 as written."""
    return World(seed=6, rules=REV6)
