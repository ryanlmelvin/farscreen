// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Security type 30: a macOS account's name and password, sent under a key
//! agreed by Diffie-Hellman.
//!
//! Apple has not published this exchange. What is here is what three open
//! implementations agree on, byte for byte: two clients, libvncclient
//! (`HandleARDAuth` in LibVNCServer 0.9.14's `libvncclient/rfbproto.c`) and noVNC
//! (`_negotiateARDAuth` in noVNC 1.7.0's `core/rfb.js`), and one server, neatvnc
//! (`apple_dh_send_public_key` and `on_apple_dh_response` in neatvnc 0.7.1's
//! `src/server.c`), which was written to let Apple's own client in.
//!
//! The server sends a generator, a key length, a prime and its public key. The
//! client answers with 128 encrypted bytes and its own public key. The 128 bytes
//! are two 64-byte fields, the name and the password, each ended by a zero byte
//! and filled out with random bytes; they are encrypted with AES-128 in ECB mode
//! under the MD5 of the shared secret. Every number is big-endian and padded on
//! the left to the key length, the shared secret included before it is hashed.
//!
//! This protects the password from someone who only listens. It does not prove
//! the server is the Mac it claims to be: whoever answers the connection can
//! read the password.

use std::io::{self, Read};

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use md5::{Digest, Md5};
use num_bigint::BigUint;

use crate::wire::{invalid, read_bytes, read_u16};

/// The longest name or password, in bytes, that fits its field with the zero
/// byte that ends it.
pub const MAX_FIELD: usize = 63;

/// The server's half of the exchange.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub generator: u16,
    /// The prime modulus; its length is the key length.
    pub prime: Vec<u8>,
    /// The server's public key, as long as the prime.
    pub server_public: Vec<u8>,
}

/// The client's half.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub credentials: [u8; 128],
    pub client_public: Vec<u8>,
}

impl Challenge {
    pub fn read(reader: &mut impl Read) -> io::Result<Self> {
        let generator = read_u16(reader)?;
        let key_len = usize::from(read_u16(reader)?);
        // neatvnc sends 256 bytes. Anything from a toy 16 bytes to 8192 bits is
        // taken; outside that the stream is not this exchange.
        if !(16..=1024).contains(&key_len) {
            return Err(invalid(format!("login key length of {key_len} bytes")));
        }
        Ok(Self {
            generator,
            prime: read_bytes(reader, key_len)?,
            server_public: read_bytes(reader, key_len)?,
        })
    }

    /// Answers with fresh random numbers.
    pub fn respond(&self, username: &str, password: &str) -> io::Result<Response> {
        let mut private = vec![0u8; self.prime.len()];
        let mut filler = [0u8; 128];
        getrandom::fill(&mut private).map_err(io::Error::other)?;
        getrandom::fill(&mut filler).map_err(io::Error::other)?;
        self.respond_with(username, password, &private, &filler)
    }

    /// Answers with the caller's private key and filler, so a test can compare
    /// the bytes with ones worked out by other tools.
    pub fn respond_with(
        &self,
        username: &str,
        password: &str,
        private: &[u8],
        filler: &[u8; 128],
    ) -> io::Result<Response> {
        for (what, field) in [("account name", username), ("password", password)] {
            if field.len() > MAX_FIELD {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("this login cannot carry a {what} longer than {MAX_FIELD} bytes"),
                ));
            }
            if field.as_bytes().contains(&0) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("the {what} contains a zero byte"),
                ));
            }
        }

        let key_len = self.prime.len();
        let prime = BigUint::from_bytes_be(&self.prime);
        let server_public = BigUint::from_bytes_be(&self.server_public);
        let one = BigUint::from(1u8);
        // A public key of 0, 1 or p-1 makes the shared secret one anybody can
        // guess. An honest server never sends one.
        if prime <= BigUint::from(3u8) || server_public <= one || server_public >= &prime - &one {
            return Err(invalid("the server's login key is not a usable one"));
        }
        let private = BigUint::from_bytes_be(private);
        let client_public = BigUint::from(self.generator).modpow(&private, &prime);
        let shared = server_public.modpow(&private, &prime);

        let key = Md5::digest(left_pad(&shared, key_len));
        let cipher = Aes128::new(&key);

        let mut credentials = *filler;
        let (fields, _) = credentials.as_chunks_mut::<64>();
        for (field, text) in fields.iter_mut().zip([username, password]) {
            field[..text.len()].copy_from_slice(text.as_bytes());
            field[text.len()] = 0;
        }
        for block in credentials.as_chunks_mut::<16>().0 {
            cipher.encrypt_block(block.into());
        }

        Ok(Response {
            credentials,
            client_public: left_pad(&client_public, key_len),
        })
    }
}

/// The number as exactly `len` big-endian bytes.
fn left_pad(n: &BigUint, len: usize) -> Vec<u8> {
    let bytes = n.to_bytes_be();
    let mut out = vec![0u8; len - bytes.len()];
    out.extend_from_slice(&bytes);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aes::cipher::BlockCipherDecrypt;

    /// The server's side, as neatvnc does it: recover the name and password
    /// from a response, given the server's private key.
    pub(crate) fn server_reads(
        prime: &[u8],
        server_private: &[u8],
        response: &Response,
    ) -> (String, String) {
        let prime_n = BigUint::from_bytes_be(prime);
        let shared = BigUint::from_bytes_be(&response.client_public)
            .modpow(&BigUint::from_bytes_be(server_private), &prime_n);
        let cipher = Aes128::new(&Md5::digest(left_pad(&shared, prime.len())));
        let mut plain = response.credentials;
        for block in plain.as_chunks_mut::<16>().0 {
            cipher.decrypt_block(block.into());
        }
        let field = |bytes: &[u8]| {
            let end = bytes.iter().position(|&b| b == 0).unwrap();
            String::from_utf8(bytes[..end].to_vec()).unwrap()
        };
        (field(&plain[..64]), field(&plain[64..]))
    }

    pub(crate) fn server_public(generator: u16, prime: &[u8], server_private: &[u8]) -> Vec<u8> {
        let prime_n = BigUint::from_bytes_be(prime);
        let public =
            BigUint::from(generator).modpow(&BigUint::from_bytes_be(server_private), &prime_n);
        left_pad(&public, prime.len())
    }

    pub(crate) fn hex(text: &str) -> Vec<u8> {
        let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
        let (pairs, _) = digits.as_chunks::<2>();
        pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    // The vectors below were worked out with other tools, not this code:
    // Python's pow() and hashlib.md5, and `openssl enc -aes-128-ecb -nopad`.
    include!("apple_dh_vectors.rs");

    #[test]
    fn the_response_matches_other_tools() {
        let v = &VECTORS[0];
        let challenge = Challenge {
            generator: v.generator,
            prime: hex(v.prime),
            server_public: hex(v.server_public),
        };
        let filler: [u8; 128] = hex(v.filler).try_into().unwrap();
        let response = challenge
            .respond_with(v.username, v.password, &hex(v.client_private), &filler)
            .unwrap();
        assert_eq!(response.client_public, hex(v.client_public));
        assert_eq!(response.credentials.to_vec(), hex(v.credentials));
    }

    /// One login in 256 has a shared secret that starts with a zero byte. It is
    /// hashed at full length; a client that drops the zero fails that login.
    #[test]
    fn a_short_shared_secret_is_padded_before_hashing() {
        let v = &VECTORS[1];
        assert!(v.shared_secret.starts_with("00"));
        let challenge = Challenge {
            generator: v.generator,
            prime: hex(v.prime),
            server_public: hex(v.server_public),
        };
        let filler: [u8; 128] = hex(v.filler).try_into().unwrap();
        let response = challenge
            .respond_with(v.username, v.password, &hex(v.client_private), &filler)
            .unwrap();
        assert_eq!(response.client_public, hex(v.client_public));
        assert_eq!(response.credentials.to_vec(), hex(v.credentials));
    }

    #[test]
    fn a_server_recovers_the_name_and_password() {
        let v = &VECTORS[0];
        let prime = hex(v.prime);
        let server_private = hex(v.server_private);
        let challenge = Challenge {
            generator: v.generator,
            server_public: server_public(v.generator, &prime, &server_private),
            prime: prime.clone(),
        };
        let response = challenge.respond("ryan", "correct horse ünïcode").unwrap();
        assert_eq!(
            server_reads(&prime, &server_private, &response),
            ("ryan".to_string(), "correct horse ünïcode".to_string())
        );
        // Fresh random numbers each time.
        assert_ne!(
            response,
            challenge.respond("ryan", "correct horse ünïcode").unwrap()
        );
    }

    #[test]
    fn a_field_too_long_to_send_is_refused_not_cut_short() {
        let v = &VECTORS[0];
        let challenge = Challenge {
            generator: v.generator,
            prime: hex(v.prime),
            server_public: hex(v.server_public),
        };
        assert!(challenge.respond("ryan", &"x".repeat(63)).is_ok());
        let err = challenge.respond("ryan", &"x".repeat(64)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn a_degenerate_server_key_is_refused() {
        let v = &VECTORS[0];
        let prime = hex(v.prime);
        let mut one = vec![0u8; prime.len()];
        *one.last_mut().unwrap() = 1;
        let mut minus_one = prime.clone();
        *minus_one.last_mut().unwrap() -= 1;
        for bad in [vec![0u8; prime.len()], one, minus_one] {
            let challenge = Challenge {
                generator: v.generator,
                prime: prime.clone(),
                server_public: bad,
            };
            assert!(challenge.respond("ryan", "secret").is_err());
        }
    }

    #[test]
    fn the_challenge_is_read_off_the_wire() {
        let v = &VECTORS[0];
        let prime = hex(v.prime);
        let mut wire = vec![0, 2, 0, prime.len() as u8];
        wire.extend_from_slice(&prime);
        wire.extend_from_slice(&hex(v.server_public));
        let challenge = Challenge::read(&mut &wire[..]).unwrap();
        assert_eq!(challenge.generator, 2);
        assert_eq!(challenge.prime, prime);
        assert_eq!(challenge.server_public, hex(v.server_public));
    }
}
