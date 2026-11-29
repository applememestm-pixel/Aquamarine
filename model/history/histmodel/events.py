"""Event schema (§2.2), signing input and strict shape checks (§6, step 1).

Events are plain dicts encoded with deterministic CBOR. Byte strings are
`bytes`; an OrderKey is the list [t, c, dev, mid]. The shape check rejects any
missing or extra field, wrong type or wrong audience for the op.
"""
from dataclasses import dataclass, field

from . import cbor
from .crypto import H, SigningKey, dev_ref, rand16, verify_strict

EV_DOMAIN = b"aquamarine/event-sig/v1\x00"
ZERO32 = bytes(32)
ZERO16 = bytes(16)
LEGACY_DEV = bytes(16)

B16, B32, INT, STR, OPT16, KEY = "b16", "b32", "int", "str", "opt16", "key"

# op name → (fields, required audience: "S", "O" or None for Account body)
CONV_OPS = {
    "create": ({"mid": B16, "nonce": B16, "author": B16, "content": STR, "reply_to": OPT16, "ttl": "optint"}, "S"),
    "edit": ({"mid": B16, "deps": "list16", "content": STR}, "S"),
    "delete": ({"mid": B16, "scope": STR, "roster": "opt32"}, None),  # E → S, M → O
    "react": ({"mid": B16, "emoji": STR, "add": "bool", "tags": "list16"}, "S"),
    "read": ({"upto": KEY}, "S"),
    "deliver": ({"upto": KEY}, "S"),
    "deleteconv": ({"from": INT, "to": INT, "roster": "opt32"}, "S"),
    "roster": ({"version": INT, "prev": B32, "owner": B16, "members": "members", "cut": "cut"}, "S"),
    "clearme": ({"upto": KEY}, "O"),
    "legacy": ({"mid": B16, "author": B16, "at": INT, "content": STR}, "O"),
}
ACCT_OPS = {
    "receipt": {"of": "ref"},
    "streamstart": {"stream": "sid", "cseq": INT, "cprev": B32, "why": STR},
    "ack": {"heads": "heads"},
    "checkpoint": {"heads": "heads", "compacted": "heads", "snapshot": B32},
}


def _ok(kind, v) -> bool:
    if kind == B16:
        return isinstance(v, bytes) and len(v) == 16
    if kind == B32:
        return isinstance(v, bytes) and len(v) == 32
    if kind == INT:
        return isinstance(v, int) and not isinstance(v, bool) and v >= 0
    if kind == STR:
        return isinstance(v, str)
    if kind == "bool":
        return isinstance(v, bool)
    if kind == OPT16:
        return v is None or _ok(B16, v)
    if kind == "opt32":
        return v is None or _ok(B32, v)
    if kind == "optint":
        return v is None or _ok(INT, v)
    if kind == "list16":
        return isinstance(v, list) and all(_ok(B16, x) for x in v)
    if kind == KEY:
        return (isinstance(v, list) and len(v) == 4 and _ok(INT, v[0]) and _ok(INT, v[1])
                and _ok(B16, v[2]) and _ok(B16, v[3]))
    if kind == "members":
        return isinstance(v, list) and all(isinstance(m, list) and len(m) == 2 and _ok(B16, m[0])
                                           and m[1] in ("owner", "admin", "member") for m in v)
    if kind == "cut":
        return isinstance(v, list) and all(isinstance(c, list) and len(c) == 2 and _ok(B32, c[0])
                                           and _ok(INT, c[1]) for c in v)
    if kind == "heads":
        return isinstance(v, dict) and all(_ok(B16, k) and isinstance(x, list) and len(x) == 2
                                           and _ok(INT, x[0]) and _ok(B32, x[1]) for k, x in v.items())
    if kind == "sid":
        return isinstance(v, list) and len(v) == 3 and _ok(B32, v[0]) and _ok(B16, v[1]) and v[2] in ("S", "O")
    if kind == "ref":
        return (isinstance(v, list) and len(v) == 4 and _ok("sid", v[0]) and _ok(INT, v[1])
                and _ok(INT, v[2]) and _ok(B32, v[3]))
    return False


def _exact(d, spec) -> bool:
    return isinstance(d, dict) and set(d) == set(spec) and all(_ok(t, d[k]) for k, t in spec.items())


HEADER = {"v": INT, "eid": B16, "actor": B16, "signer": B32, "log": B16, "dseq": INT,
          "prev": B32, "dset": B32, "hlc": "hlc", "body": "body"}


def shape_ok(ev) -> bool:
    """§6 step 1 on the decoded value."""
    if not isinstance(ev, dict) or set(ev) != set(HEADER) or ev["v"] != 1:
        return False
    for k, t in HEADER.items():
        if t == "hlc":
            h = ev[k]
            if not (isinstance(h, list) and len(h) == 2 and _ok(INT, h[0]) and _ok(INT, h[1]) and h[1] < 65536):
                return False
        elif t != "body" and not _ok(t, ev[k]):
            return False
    if ev["dseq"] < 1:
        return False
    b = ev["body"]
    if not isinstance(b, dict) or "t" not in b:
        return False
    if b["t"] == "acct":
        if set(b) != {"t", "op"} or not isinstance(b["op"], dict):
            return False
        op = b["op"]
        spec = ACCT_OPS.get(op.get("k"))
        return spec is not None and _exact({k: v for k, v in op.items() if k != "k"}, spec)
    if b["t"] != "conv":
        return False
    if set(b) != {"t", "conv", "epoch", "aud", "cseq", "cprev", "op"}:
        return False
    if not (_ok(B16, b["conv"]) and _ok(INT, b["epoch"]) and b["aud"] in ("S", "O")
            and _ok(INT, b["cseq"]) and b["cseq"] >= 1 and _ok(B32, b["cprev"])):
        return False
    op = b["op"]
    if not isinstance(op, dict) or op.get("k") not in CONV_OPS:
        return False
    spec, aud = CONV_OPS[op["k"]]
    if not _exact({k: v for k, v in op.items() if k != "k"}, spec):
        return False
    if op["k"] == "delete":
        if op["scope"] not in ("E", "M"):
            return False
        aud = "S" if op["scope"] == "E" else "O"
    return b["aud"] == aud


@dataclass(frozen=True)
class SignedEvent:
    raw: bytes          # cbor(ev) exactly as signed
    sig: bytes
    ev: dict = field(compare=False, hash=False)
    ehash: bytes = field(compare=False, hash=False)

    @staticmethod
    def build(ev: dict, key: SigningKey) -> "SignedEvent":
        raw = cbor.enc(ev)
        sig = key.sign(EV_DOMAIN, raw)
        return SignedEvent(raw, sig, ev, H(b"aq-ev-hash-v1", raw, sig))

    @staticmethod
    def parse(raw: bytes, sig: bytes) -> "SignedEvent | None":
        """§6 steps 1–3: strict decode, shape, verify_strict, log == DevRef(signer)."""
        try:
            ev = cbor.dec(raw)
        except cbor.CborError:
            return None
        if cbor.enc(ev) != raw or not shape_ok(ev):
            return None
        if not verify_strict(ev["signer"], EV_DOMAIN, raw, sig):
            return None
        if ev["log"] != dev_ref(ev["signer"]):
            return None
        return SignedEvent(raw, sig, ev, H(b"aq-ev-hash-v1", raw, sig))

    def wire(self) -> tuple[bytes, bytes]:
        return self.raw, self.sig

    # convenience accessors
    @property
    def body(self):
        return self.ev["body"]

    @property
    def op(self):
        return self.ev["body"]["op"]

    @property
    def is_conv(self):
        return self.ev["body"]["t"] == "conv"

    @property
    def stream(self):
        b = self.ev["body"]
        return (self.ev["signer"], b["conv"], b["aud"])

    @property
    def hlc(self):
        return tuple(self.ev["hlc"])


def order_key(create: SignedEvent) -> tuple:
    """§4.2: (hlc, DevRef(signer), mid); LegacyImport — (at_ms, 0), LEGACY."""
    op = create.op
    if op["k"] == "legacy":
        return (op["at"], 0, LEGACY_DEV, op["mid"])
    return (create.ev["hlc"][0], create.ev["hlc"][1], create.ev["log"], op["mid"])


def new_eid() -> bytes:
    return rand16()
