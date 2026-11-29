"""Keys, signatures, hashes and AEAD as the document fixes them (§5.2, §6).

BLAKE3 and Ed25519 are the real primitives. `verify_strict` is modelled as
the RFC 8032 check plus the two rejections `ed25519-dalek::verify_strict`
adds: a non-canonical S (S >= L) and a small-order public key.
"""
import hashlib
import hmac
import os

import blake3
from cryptography.exceptions import InvalidSignature, InvalidTag
from cryptography.hazmat.primitives.asymmetric.ed25519 import (
    Ed25519PrivateKey,
    Ed25519PublicKey,
)
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

L = 2**252 + 27742317777372353535851937790883648493

# Encodings of the eight small-order points (canonical forms).
SMALL_ORDER = {
    bytes.fromhex(h)
    for h in (
        "0100000000000000000000000000000000000000000000000000000000000000",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0000000000000000000000000000000000000000000000000000000000000080",
        "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
        "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
        "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc85",
        "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac03fa",
    )
}


def H(label: bytes, *parts: bytes) -> bytes:
    h = blake3.blake3(label)
    for p in parts:
        h.update(p)
    return h.digest()


RNG = None   # a random.Random set by the World for reproducible runs; None → os.urandom


def _rand(n):
    return RNG.randbytes(n) if RNG is not None else os.urandom(n)


class SigningKey:
    def __init__(self, seed: bytes | None = None):
        self._sk = Ed25519PrivateKey.from_private_bytes(seed or _rand(32))
        self.pk = self._sk.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)

    def sign(self, domain: bytes, msg: bytes) -> bytes:
        return self._sk.sign(domain + msg)


def verify_strict(pk: bytes, domain: bytes, msg: bytes, sig: bytes) -> bool:
    if len(pk) != 32 or len(sig) != 64 or pk in SMALL_ORDER:
        return False
    if int.from_bytes(sig[32:], "little") >= L:
        return False
    try:
        Ed25519PublicKey.from_public_bytes(pk).verify(sig, domain + msg)
        return True
    except (InvalidSignature, ValueError):
        return False


def dev_ref(pk: bytes) -> bytes:
    return H(b"aq-dev-v1", pk)[:16]


def rand16() -> bytes:
    return _rand(16)


# --- recovery key: as backup.rs, plus the signing derivation of §5.2 ---

def hkdf_sha256(ikm: bytes, info: bytes, length: int = 32) -> bytes:
    prk = hmac.new(b"\x00" * 32, ikm, hashlib.sha256).digest()  # salt = none → zeros (RFC 5869)
    out, t, i = b"", b"", 1
    while len(out) < length:
        t = hmac.new(prk, t + info + bytes([i]), hashlib.sha256).digest()
        out += t
        i += 1
    return out[:length]


def recovery_signing_key(entropy: bytes) -> SigningKey:
    assert len(entropy) == 32
    return SigningKey(hkdf_sha256(entropy, b"aq-recovery-sign-v1"))


# --- AEAD for relay segments (§6) ---

def seal(key: bytes, aad: bytes, plaintext: bytes) -> bytes:
    nonce = os.urandom(12)
    return nonce + ChaCha20Poly1305(key).encrypt(nonce, plaintext, aad)


def open_sealed(key: bytes, aad: bytes, blob: bytes) -> bytes | None:
    try:
        return ChaCha20Poly1305(key).decrypt(blob[:12], blob[12:], aad)
    except (InvalidTag, ValueError):
        return None
