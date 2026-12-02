#!/usr/bin/env python3
# Farscreen — Copyright (C) 2026 Ryan L. Melvin
# SPDX-License-Identifier: GPL-3.0-only
"""Writes crates/rfb/src/auth/apple_dh_vectors.rs: known answers for the type 30
login, worked out without any of Farscreen's code. The arithmetic is Python's
pow(), the hash is hashlib's MD5 and the cipher is the openssl command.

    scripts/apple-dh-vectors.py > crates/rfb/src/auth/apple_dh_vectors.rs

The prime and the private keys are fixed, so the output is the same every run.
"""
import hashlib
import subprocess

GENERATOR = 2
# A 512-bit safe prime from `openssl prime -generate -bits 512 -safe -hex`.
PRIME = int(
    "ceee377efd85bd65f49d14018f42103b08334a98d14124c1ad37aa66d96e6eef8363aacc00a90606dd3c350a6a090d6411c7baafe335a17f973b7589af3d9287",
    16,
)
KEY_LEN = (PRIME.bit_length() + 7) // 8


def fixed(label: str, length: int) -> bytes:
    """Bytes that look random but come from the label alone."""
    out = b""
    counter = 0
    while len(out) < length:
        out += hashlib.sha256(f"{label}/{counter}".encode()).digest()
        counter += 1
    return out[:length]


def aes_128_ecb(key: bytes, plain: bytes) -> bytes:
    return subprocess.run(
        ["openssl", "enc", "-aes-128-ecb", "-nopad", "-K", key.hex()],
        input=plain, capture_output=True, check=True,
    ).stdout


def vector(name: str, username: str, password: str, short_secret: bool) -> str:
    server_private = int.from_bytes(fixed(f"{name}/server", KEY_LEN), "big") % PRIME
    server_public = pow(GENERATOR, server_private, PRIME)
    attempt = 0
    while True:
        client_private = int.from_bytes(fixed(f"{name}/client/{attempt}", KEY_LEN), "big") % PRIME
        shared = pow(server_public, client_private, PRIME).to_bytes(KEY_LEN, "big")
        if (shared[0] == 0) == short_secret:
            break
        attempt += 1
    client_public = pow(GENERATOR, client_private, PRIME)

    filler = fixed(f"{name}/filler", 128)
    plain = bytearray(filler)
    for offset, text in ((0, username), (64, password)):
        data = text.encode() + b"\0"
        plain[offset:offset + len(data)] = data
    credentials = aes_128_ecb(hashlib.md5(shared).digest(), bytes(plain))
    assert len(credentials) == 128

    def h(n) -> str:
        data = n if isinstance(n, bytes) else n.to_bytes(KEY_LEN, "big")
        return f'"{data.hex()}"'

    return f"""    Vector {{
        generator: {GENERATOR},
        prime: {h(PRIME)},
        server_private: {h(server_private)},
        server_public: {h(server_public)},
        client_private: {h(client_private)},
        client_public: {h(client_public)},
        shared_secret: {h(shared)},
        username: "{username}",
        password: "{password}",
        filler: {h(filler)},
        credentials: {h(credentials)},
    }},
"""


print("""// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

// Written by scripts/apple-dh-vectors.py. Do not edit: run the script again.

pub(crate) struct Vector {
    pub generator: u16,
    pub prime: &'static str,
    #[allow(dead_code)]
    pub server_private: &'static str,
    pub server_public: &'static str,
    pub client_private: &'static str,
    pub client_public: &'static str,
    pub shared_secret: &'static str,
    pub username: &'static str,
    pub password: &'static str,
    pub filler: &'static str,
    pub credentials: &'static str,
}

pub(crate) const VECTORS: [Vector; 2] = [""")
print(vector("plain", "ryan", "correct horse battery staple", short_secret=False), end="")
print(vector("short", "administrator", "p@ss word/63", short_secret=True), end="")
print("];")
