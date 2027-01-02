"""Built-in stand-in for `uuid`: `UUID` made from text or bytes, `uuid3`, `uuid4` and `uuid5`."""
import hashlib as _hashlib
import os as _os
from typing import Any


def _plain(digits):
    return bytes.fromhex(digits)


class UUID:
    def __init__(self, hex: Any = None, bytes: Any = None, *, version: Any = None):
        if (hex is None) == (bytes is None):
            raise TypeError("one of the hex, bytes, bytes_le, fields, or int arguments must be given")
        if hex is not None:
            digits = hex.replace("urn:", "").replace("uuid:", "")
            digits = digits.strip("{}").replace("-", "")
            if len(digits) != 32:
                raise ValueError("badly formed hexadecimal UUID string")
            for digit in digits:
                if digit not in "0123456789abcdefABCDEF":
                    raise ValueError(f"invalid literal for int() with base 16: {digits!r}")
            digits = digits.lower()
        else:
            if len(bytes) != 16:
                raise ValueError("bytes is not a 16-char string")
            digits = bytes.hex()
        if version is not None:
            if not 1 <= version <= 5:
                raise ValueError("illegal version number")
            fixed = "89ab"[int(digits[16], 16) % 4]
            digits = digits[:12] + str(version) + digits[13:16] + fixed + digits[17:]
        self._hex = digits

    @property
    def hex(self):
        return self._hex

    @property
    def bytes(self):
        return _plain(self._hex)

    @property
    def version(self):
        if self._hex[16] in "89ab":
            return int(self._hex[12], 16)
        return None

    @property
    def urn(self):
        return "urn:uuid:" + str(self)

    def __str__(self):
        h = self._hex
        return f"{h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}"

    def __repr__(self):
        return f"UUID({str(self)!r})"

    def __eq__(self, other):
        return isinstance(other, UUID) and self._hex == other._hex

    def __hash__(self):
        return hash(self._hex)

    def __lt__(self, other):
        return self._hex < other._hex


def uuid4():
    return UUID(bytes=_os.urandom(16), version=4)


def uuid3(namespace, name):
    data = name.encode("utf-8") if isinstance(name, str) else name
    return UUID(bytes=_hashlib.md5(namespace.bytes + data).digest()[:16], version=3)


def uuid5(namespace, name):
    data = name.encode("utf-8") if isinstance(name, str) else name
    return UUID(bytes=_hashlib.sha1(namespace.bytes + data).digest()[:16], version=5)


NAMESPACE_DNS = UUID("6ba7b810-9dad-11d1-80b4-00c04fd430c8")
NAMESPACE_URL = UUID("6ba7b811-9dad-11d1-80b4-00c04fd430c8")
NAMESPACE_OID = UUID("6ba7b812-9dad-11d1-80b4-00c04fd430c8")
NAMESPACE_X500 = UUID("6ba7b814-9dad-11d1-80b4-00c04fd430c8")
