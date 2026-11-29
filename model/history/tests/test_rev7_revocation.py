from histmodel.dset import Chain, DsetOp
from histmodel.rules import REV7
from histmodel.world import World


def test_recovery_revokes_thief_and_stale_fork_cannot_revoke_victim():
    w = World(seed=511, rules=REV7)
    thief, victim, witness = w.account('alice', 3)
    rec = w.accounts['alice']['recovery']
    genesis = next(iter(thief.my_chain().ops.values()))
    account = thief.account
    cut = [0, bytes(32)]
    revoked = DsetOp.build(account, 2, [genesis.head],
                           {'k': 'revoke', 'dev': thief.pk, 'cutoff': cut}, (10, 0), 'rec', rec)
    request = DsetOp.build(account, 2, [genesis.head],
                           {'k': 'revoke', 'dev': victim.pk, 'cutoff': cut}, (1, 0), 'dev', thief.key)
    confirmed = DsetOp.build(account, 3, [request.head],
                             {'k': 'confirm', 'op': request.head, 'cutoff': cut}, (2, 0), 'dev', witness.key)
    for order in [(revoked, request, confirmed), (request, confirmed, revoked)]:
        chain = Chain(account, REV7)
        chain.add(genesis)
        for op in order:
            chain.add(op)
        state = chain.state()
        assert thief.pk in state.revoked
        assert victim.pk in state.active and victim.pk not in state.revoked
