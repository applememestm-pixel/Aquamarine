"""Simulation harness: clock, accounts, devices, conversations, settling.

The World also records every event and device-set operation into a Universe
for the oracle. Devices never read the Universe.
"""
import os
import random

from .crypto import H, SigningKey, dev_ref, rand16, recovery_signing_key
from .device import Conv, Device
from .dset import Chain, genesis_op, next_op
from .net import Network, Relay
from .oracle import Universe, view as oracle_view
from .rules import REV6


class World:
    def __init__(self, seed=0, rules=REV6, dup=0.1):
        self.rng = random.Random(seed)
        from . import crypto
        crypto.RNG = random.Random(seed * 7919 + 1)
        self.rules = rules
        self.T = 1_800_000_000_000
        self.server_skew = 0
        self.net = Network(self.rng, dup=dup)
        self.directory = Relay(os.urandom(32))
        self._relays = {}
        self.devices = {}
        self.dev_by_pk = {}
        self.accounts = {}           # name → {"uid", "recovery", "entropy", "devices": [names]}
        self.U = Universe()
        self.attest_box = {}
        self.legacy_inbox = {}       # device name → frames
        self.hist = {}               # (account, conv) → rows written by old devices (§11.3)

    # ---------------------------------------------------------------- bookkeeping for the oracle
    def universe_add(self, se):
        self.U.events[se.ehash] = se

    def universe_add_op(self, op):
        acc = op.d["account"]
        ch = self.U.chains.setdefault(acc, Chain(acc, self.rules))
        ch.add(op)

    def relay(self, account):
        if account not in self._relays:
            self._relays[account] = Relay(H(b"history-key", account))
        return self._relays[account]

    def name_of(self, pk):
        return self.dev_by_pk[pk].name

    # ---------------------------------------------------------------- setup
    def account(self, name, ndev=1, ev1=True):
        uid = H(b"uid", name.encode())[:16]
        entropy = self.rng.randbytes(32)
        rec = recovery_signing_key(entropy)
        keys = [SigningKey() for _ in range(ndev)]
        self.accounts[name] = {"uid": uid, "recovery": rec, "entropy": entropy, "devices": []}
        devs = []
        for i, k in enumerate(keys):
            d = Device(self, f"{name}{i + 1}", uid, k, self.rules, ev1=ev1 if i == ndev - 1 else True)
            self._register(name, d)
            devs.append(d)
        op = genesis_op(uid, keys[0], [k.pk for k in keys], rec.pk, hlc=(self.T, 0))
        devs[0].submit_op(op)
        for d in devs:
            d.refresh_chain(uid)
        return devs

    def _register(self, acc_name, d):
        self.devices[d.name] = d
        self.dev_by_pk[d.pk] = d
        self.net.register(d)
        self.accounts[acc_name]["devices"].append(d.name)

    def add_device(self, acc_name, by: Device, ev1=True):
        a = self.accounts[acc_name]
        k = SigningKey()
        d = Device(self, f"{acc_name}{len(a['devices']) + 1}", a["uid"], k, self.rules, ev1=ev1)
        self._register(acc_name, d)
        op = next_op(by.my_chain(), {"k": "add", "dev": k.pk}, by.key, hlc=by._tick_hlc())
        by.submit_op(op)
        d.refresh_chain(a["uid"])
        for c in by.convs.values():
            d.convs.setdefault(c.id, Conv(c.id, c.members, c.group, c.owner))
        return d

    def conv(self, members, group=False, owner=None):
        uids = [self.accounts[m]["uid"] for m in members]
        if group:
            cid = rand16()
        else:
            a, b = sorted(uids)
            cid = H(b"aq-conv-dm-v1", a, b)[:16]
        owner_uid = self.accounts[owner]["uid"] if owner else (uids[0] if group else None)
        self.U.convs[cid] = {"members": set(uids), "group": group, "owner": owner_uid}
        for m in members:
            for dn in self.accounts[m]["devices"]:
                self.devices[dn].convs[cid] = Conv(cid, uids, group, owner_uid)
        return cid

    def uid(self, name):
        return self.accounts[name]["uid"]

    # ---------------------------------------------------------------- running
    def advance(self, ms):
        self.T += ms
        for d in self.devices.values():
            d.tick()

    def settle(self, rounds=3):
        for _ in range(rounds):
            self.net.run()
            for d in list(self.devices.values()):
                for acc in list(d.chains):
                    d.refresh_chain(acc)
                d.sync_relay()
            self.net.run()

    def oracle(self, conv, account_name):
        return oracle_view(self.U, conv, self.uid(account_name), self.rules)

    # ---------------------------------------------------------------- old clients (§11)
    def legacy_frame(self, se):
        o = se.op
        return {"k": o["k"], "author": se.ev["actor"], "at": se.ev["hlc"][0],
                "text": o.get("content"), "mid": o.get("mid")}

    def legacy_receive(self, dev, src, frame):
        self.legacy_inbox.setdefault(dev.name, []).append(frame)
