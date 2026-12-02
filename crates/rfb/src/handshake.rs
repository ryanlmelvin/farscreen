// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The opening of an RFB session: the two sides trade protocol versions, then
//! the server lists the security types it will accept.

use std::fmt;
use std::io::{self, Read, Write};

/// A protocol version, on the wire as the twelve bytes `RFB xxx.yyy\n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

impl ProtocolVersion {
    pub const V3_3: Self = Self { major: 3, minor: 3 };
    pub const V3_7: Self = Self { major: 3, minor: 7 };
    pub const V3_8: Self = Self { major: 3, minor: 8 };
    /// What macOS Screen Sharing announces: 3.8 plus Apple's extensions.
    pub const APPLE: Self = Self {
        major: 3,
        minor: 889,
    };

    pub fn parse(bytes: &[u8; 12]) -> Option<Self> {
        let digits = |b: &[u8]| -> Option<u16> {
            b.iter().try_fold(0u16, |n, c| {
                c.is_ascii_digit().then(|| n * 10 + u16::from(c - b'0'))
            })
        };
        if &bytes[..4] != b"RFB " || bytes[7] != b'.' || bytes[11] != b'\n' {
            return None;
        }
        Some(Self {
            major: digits(&bytes[4..7])?,
            minor: digits(&bytes[8..11])?,
        })
    }

    pub fn to_bytes(self) -> [u8; 12] {
        let mut out = [0u8; 12];
        out.copy_from_slice(format!("RFB {:03}.{:03}\n", self.major, self.minor).as_bytes());
        out
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// A security type number from the server's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityType(pub u8);

impl SecurityType {
    pub const NONE: Self = Self(1);
    pub const VNC_PASSWORD: Self = Self(2);
    /// Apple Remote Desktop: a macOS account's name and password, sent under a
    /// Diffie-Hellman key.
    pub const APPLE_DH: Self = Self(30);

    /// A name for the types this client knows. The other numbers a Mac offers
    /// are Apple's own and stay nameless until each is checked against a real Mac.
    pub fn name(self) -> Option<&'static str> {
        Some(match self.0 {
            1 => "none",
            2 => "VNC password",
            16 => "Tight",
            18 => "TLS",
            19 => "VeNCrypt",
            30 => "Apple Remote Desktop (Diffie-Hellman)",
            _ => return None,
        })
    }
}

impl fmt::Display for SecurityType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => write!(f, "{} ({name})", self.0),
            None => write!(f, "{}", self.0),
        }
    }
}

/// What a server offered before any login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The version the server announced.
    pub server: ProtocolVersion,
    /// The version sent in answer.
    pub client: ProtocolVersion,
    /// The security types it will accept, or its reason for refusing the connection.
    pub security: Result<Vec<SecurityType>, String>,
}

/// Runs the handshake up to the server's security types and stops there.
///
/// `client` is the version to answer with; `None` answers 3.8 to anything newer
/// than 3.8, as most VNC clients do. A Mac may offer a different list to a client
/// that answers with Apple's own 3.889, which is why the caller can choose.
pub fn probe<S: Read + Write>(mut stream: S, client: Option<ProtocolVersion>) -> io::Result<Offer> {
    let mut banner = [0u8; 12];
    stream.read_exact(&mut banner)?;
    let server = ProtocolVersion::parse(&banner).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "not an RFB server: it opened with {:?}",
                String::from_utf8_lossy(&banner)
            ),
        )
    })?;
    let client = client.unwrap_or(match server {
        v if v >= ProtocolVersion::V3_8 => ProtocolVersion::V3_8,
        v if v >= ProtocolVersion::V3_7 => ProtocolVersion::V3_7,
        _ => ProtocolVersion::V3_3,
    });
    stream.write_all(&client.to_bytes())?;
    stream.flush()?;

    let security = if client >= ProtocolVersion::V3_7 {
        // 3.7 and later: a count, then that many one-byte types. A count of zero
        // is a refusal, and a reason follows.
        match read_u8(&mut stream)? {
            0 => Err(read_reason(&mut stream)?),
            count => {
                let mut types = vec![0u8; usize::from(count)];
                stream.read_exact(&mut types)?;
                Ok(types.into_iter().map(SecurityType).collect())
            }
        }
    } else {
        // 3.3: the server picks the one type itself; zero is a refusal.
        match read_u32(&mut stream)? {
            0 => Err(read_reason(&mut stream)?),
            n => Ok(vec![SecurityType(u8::try_from(n).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "security type out of range")
            })?)]),
        }
    };
    Ok(Offer {
        server,
        client,
        security,
    })
}

fn read_u8(stream: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    stream.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_u32(stream: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    stream.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_reason(stream: &mut impl Read) -> io::Result<String> {
    // A hostile server could claim a 4 GB reason; no real one is longer than a line.
    let len = read_u32(stream)?.min(4096) as usize;
    let mut text = vec![0u8; len];
    stream.read_exact(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scripted server: hands out `input` and records what the client sent.
    struct Script<'a> {
        input: &'a [u8],
        sent: Vec<u8>,
    }

    impl<'a> Script<'a> {
        fn new(input: &'a [u8]) -> Self {
            Self {
                input,
                sent: Vec::new(),
            }
        }
    }

    impl Read for Script<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Script<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn version_round_trips() {
        for v in [
            ProtocolVersion::V3_3,
            ProtocolVersion::V3_8,
            ProtocolVersion::APPLE,
        ] {
            assert_eq!(ProtocolVersion::parse(&v.to_bytes()), Some(v));
        }
        assert_eq!(&ProtocolVersion::APPLE.to_bytes(), b"RFB 003.889\n");
        assert_eq!(ProtocolVersion::parse(b"RFB 003.8x9\n"), None);
        assert_eq!(ProtocolVersion::parse(b"HTTP/1.1 200"), None);
    }

    #[test]
    fn a_mac_is_answered_with_3_8_by_default() {
        let mut server = Script::new(b"RFB 003.889\n\x02\x1e\x02");
        let offer = probe(&mut server, None).unwrap();
        assert_eq!(offer.server, ProtocolVersion::APPLE);
        assert_eq!(offer.client, ProtocolVersion::V3_8);
        assert_eq!(
            offer.security,
            Ok(vec![SecurityType::APPLE_DH, SecurityType::VNC_PASSWORD])
        );
        assert_eq!(server.sent, b"RFB 003.008\n");
    }

    #[test]
    fn the_caller_can_answer_as_apples_client() {
        let mut server = Script::new(b"RFB 003.889\n\x01\x1e");
        let offer = probe(&mut server, Some(ProtocolVersion::APPLE)).unwrap();
        assert_eq!(offer.client, ProtocolVersion::APPLE);
        assert_eq!(server.sent, b"RFB 003.889\n");
    }

    #[test]
    fn a_refusal_carries_its_reason() {
        let mut server = Script::new(b"RFB 003.008\n\x00\x00\x00\x00\x08Too many");
        let offer = probe(&mut server, None).unwrap();
        assert_eq!(offer.security, Err("Too many".to_string()));
    }

    #[test]
    fn a_3_3_server_names_its_one_type() {
        let mut server = Script::new(b"RFB 003.003\n\x00\x00\x00\x02");
        let offer = probe(&mut server, None).unwrap();
        assert_eq!(offer.client, ProtocolVersion::V3_3);
        assert_eq!(offer.security, Ok(vec![SecurityType::VNC_PASSWORD]));
    }

    #[test]
    fn something_that_is_not_rfb_is_an_error() {
        let mut server = Script::new(b"SSH-2.0-OpenSSH_9.6\r\n");
        let err = probe(&mut server, None).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
