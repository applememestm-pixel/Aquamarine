"""Deterministic CBOR (RFC 8949 §4.2.1) — the subset the protocol uses.

Strict decoding: shortest-form integers and lengths only, map keys sorted by
their encoded bytes without duplicates, no indefinite lengths, no floats, no
tags, no trailing bytes. Anything else is rejected (N18).
"""


class CborError(ValueError):
    pass


def _head(major: int, n: int) -> bytes:
    if n < 24:
        return bytes([major << 5 | n])
    for ai, size in ((24, 1), (25, 2), (26, 4), (27, 8)):
        if n < 1 << (8 * size):
            return bytes([major << 5 | ai]) + n.to_bytes(size, "big")
    raise CborError("integer too large")


def enc(x) -> bytes:
    if x is False:
        return b"\xf4"
    if x is True:
        return b"\xf5"
    if x is None:
        return b"\xf6"
    if isinstance(x, int):
        return _head(0, x) if x >= 0 else _head(1, -1 - x)
    if isinstance(x, (bytes, bytearray)):
        return _head(2, len(x)) + bytes(x)
    if isinstance(x, str):
        b = x.encode("utf-8")
        return _head(3, len(b)) + b
    if isinstance(x, (list, tuple)):
        return _head(4, len(x)) + b"".join(enc(i) for i in x)
    if isinstance(x, dict):
        items = sorted((enc(k), enc(v)) for k, v in x.items())
        keys = [k for k, _ in items]
        if len(set(keys)) != len(keys):
            raise CborError("duplicate key")
        return _head(5, len(items)) + b"".join(k + v for k, v in items)
    raise CborError(f"unsupported type {type(x).__name__}")


def dec(b: bytes):
    v, i = _dec(memoryview(bytes(b)), 0)
    if i != len(b):
        raise CborError("trailing bytes")
    return v


def _arg(m, i):
    if i >= len(m):
        raise CborError("truncated")
    ib = m[i]
    major, ai = ib >> 5, ib & 31
    i += 1
    if ai < 24:
        return major, ai, i
    sizes = {24: 1, 25: 2, 26: 4, 27: 8}
    if ai not in sizes:
        raise CborError("indefinite length or reserved")
    s = sizes[ai]
    if i + s > len(m):
        raise CborError("truncated")
    n = int.from_bytes(m[i:i + s], "big")
    if (s == 1 and n < 24) or (s > 1 and n < 1 << (8 * s // 2)):
        raise CborError("non-shortest integer")
    return major, n, i + s


def _dec(m, i):
    if i < len(m) and m[i] in (0xF4, 0xF5, 0xF6):
        return {0xF4: False, 0xF5: True, 0xF6: None}[m[i]], i + 1
    major, n, i = _arg(m, i)
    if major == 0:
        return n, i
    if major == 1:
        return -1 - n, i
    if major in (2, 3):
        if i + n > len(m):
            raise CborError("truncated")
        raw = bytes(m[i:i + n])
        if major == 3:
            try:
                return raw.decode("utf-8"), i + n
            except UnicodeDecodeError as e:
                raise CborError("bad utf-8") from e
        return raw, i + n
    if major == 4:
        out = []
        for _ in range(n):
            v, i = _dec(m, i)
            out.append(v)
        return out, i
    if major == 5:
        out, last = {}, None
        for _ in range(n):
            ks = i
            k, i = _dec(m, i)
            kb = bytes(m[ks:i])
            if last is not None and kb <= last:
                raise CborError("map keys not sorted or duplicate")
            last = kb
            if isinstance(k, (list, dict)):
                raise CborError("unsupported key")
            v, i = _dec(m, i)
            out[k] = v
        return out, i
    raise CborError("unsupported major type")
