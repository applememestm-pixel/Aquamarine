from histmodel.rules import REV7
from histmodel.world import World


def test_added_device_cannot_approve_creator_revoke():
    w = World(seed=411, rules=REV7)
    thief, victim, witness = w.account('alice', 3)
    w.settle()
    accomplice = w.add_device('alice', thief)
    w.settle()
    req = thief.propose_revoke(victim.pk)
    w.settle()
    accomplice.dset_op({'k': 'confirm', 'op': req.head, 'cutoff': [0, bytes(32)], 'evidence': []})
    w.settle()
    assert victim.pk in witness.my_chain().state().active


def test_requester_cannot_confirm_own_revoke():
    w = World(seed=412, rules=REV7)
    requester, victim, witness = w.account('alice', 3)
    w.settle()
    req = requester.propose_revoke(victim.pk)
    requester.dset_op({'k': 'confirm', 'op': req.head, 'cutoff': [0, bytes(32)], 'evidence': []})
    w.settle()
    assert victim.pk in witness.my_chain().state().active


def test_original_trusted_device_can_confirm_revoke():
    w = World(seed=413, rules=REV7)
    requester, victim, witness = w.account('alice', 3)
    w.settle()
    req = requester.propose_revoke(victim.pk)
    w.settle()
    witness.dset_op({'k': 'confirm', 'op': req.head, 'cutoff': [0, bytes(32)], 'evidence': []})
    w.settle()
    assert victim.pk in requester.my_chain().state().revoked


def test_added_device_cannot_start_or_cosign_revoke():
    w = World(seed=414, rules=REV7)
    thief, victim, witness = w.account('alice', 3)
    w.settle()
    accomplice = w.add_device('alice', thief)
    w.settle()
    accomplice.propose_revoke(victim.pk)
    w.settle()
    assert not witness.my_chain().state().pending
    req = thief.propose_revoke(victim.pk)
    w.settle()
    accomplice.dset_op({'k': 'cosign', 'op': req.head})
    w.settle()
    assert victim.pk in witness.my_chain().state().active
