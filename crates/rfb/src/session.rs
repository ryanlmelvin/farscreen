// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! From the first byte to a session: the handshake, the login and the exchange
//! of ClientInit and ServerInit.

use std::fmt;
use std::io::{self, Read, Write};

use crate::auth::apple_dh::Challenge;
use crate::handshake::{self, Offer, ProtocolVersion, SecurityType, read_reason};
use crate::pixel::PixelFormat;
use crate::wire::{read_text, read_u16, read_u32};

/// What the client has to log in with.
#[derive(Clone, Copy)]
pub enum Login<'a> {
    /// Nothing: only a server that asks for no login will do.
    Anonymous,
    /// An account on the Mac.
    Account {
        username: &'a str,
        password: &'a str,
    },
}

/// The server's description of itself, sent once the client is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInit {
    pub width: u16,
    pub height: u16,
    /// The pixel format the server would use if the client asked for none.
    pub format: PixelFormat,
    /// The screen's name: for a Mac, the computer's name.
    pub name: String,
}

/// A session that has begun.
#[derive(Clone, Debug)]
pub struct Connected {
    pub offer: Offer,
    /// The security type the client chose from the offer.
    pub security: SecurityType,
    pub init: ServerInit,
}

#[derive(Debug)]
pub enum ConnectError {
    Io(io::Error),
    /// The server turned the connection away before any login, and said why.
    Refused(String),
    /// The server offers no login this client knows.
    Unsupported(Vec<SecurityType>),
    /// The server wants an account's name and password, and none was given.
    AccountRequired,
    /// The server rejected the login. The text is its reason, often empty.
    Denied(String),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Refused(reason) => write!(f, "the server refused the connection: {reason}"),
            Self::Unsupported(types) => {
                write!(f, "the server offers no login this client knows (types")?;
                for t in types {
                    write!(f, " {}", t.0)?;
                }
                write!(f, ")")
            }
            Self::AccountRequired => write!(f, "the server asks for an account name and password"),
            Self::Denied(reason) if reason.is_empty() => {
                write!(f, "the server rejected the name or password")
            }
            Self::Denied(reason) => write!(f, "the server rejected the login: {reason}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Which of the offered security types to use. No login at all wins when the
/// server allows it; otherwise the account login, if there is an account.
fn choose(types: &[SecurityType], login: &Login<'_>) -> Result<SecurityType, ConnectError> {
    if types.contains(&SecurityType::NONE) {
        Ok(SecurityType::NONE)
    } else if types.contains(&SecurityType::APPLE_DH) {
        match login {
            Login::Account { .. } => Ok(SecurityType::APPLE_DH),
            Login::Anonymous => Err(ConnectError::AccountRequired),
        }
    } else {
        Err(ConnectError::Unsupported(types.to_vec()))
    }
}

/// Opens a session on a fresh connection, sharing the screen with whoever else
/// is looking at it.
pub fn connect<S: Read + Write>(
    stream: &mut S,
    login: &Login<'_>,
) -> Result<Connected, ConnectError> {
    let offer = handshake::open(stream, None)?;
    let types = match &offer.security {
        Ok(types) => types,
        Err(reason) => return Err(ConnectError::Refused(reason.clone())),
    };
    let security = choose(types, login)?;
    // A 3.3 server has already decided; later ones are told the choice.
    if offer.client >= ProtocolVersion::V3_7 {
        stream.write_all(&[security.0])?;
        stream.flush()?;
    }

    if let (SecurityType::APPLE_DH, Login::Account { username, password }) = (security, login) {
        let response = Challenge::read(stream)?.respond(username, password)?;
        // One write: the two parts are one message.
        let mut message = response.credentials.to_vec();
        message.extend_from_slice(&response.client_public);
        stream.write_all(&message)?;
        stream.flush()?;
    }

    // SecurityResult. Before 3.8 a server that asked for no login sends none.
    if security != SecurityType::NONE || offer.client >= ProtocolVersion::V3_8 {
        let result = read_u32(stream)?;
        if result != 0 {
            // 3.8 follows a failure with a reason. A server that hangs up
            // instead has still said no.
            let reason = if offer.client >= ProtocolVersion::V3_8 {
                read_reason(stream).unwrap_or_default()
            } else {
                String::new()
            };
            return Err(ConnectError::Denied(reason));
        }
    }

    // ClientInit: one byte, non-zero to share the screen with other viewers.
    stream.write_all(&[1])?;
    stream.flush()?;

    let init = ServerInit {
        width: read_u16(stream)?,
        height: read_u16(stream)?,
        format: PixelFormat::read(stream)?,
        name: String::from_utf8_lossy(&read_text(stream, 1024)?).into_owned(),
    };
    Ok(Connected {
        offer: offer.clone(),
        security,
        init,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::apple_dh::Response;
    use crate::auth::apple_dh::tests::{VECTORS, hex, server_public, server_reads};

    /// A server on the other end of an in-memory connection, driven by a
    /// closure on its own thread.
    fn against<F>(server: F, login: Login<'_>) -> Result<Connected, ConnectError>
    where
        F: FnOnce(&mut std::net::TcpStream) + Send + 'static,
    {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            server(&mut stream);
        });
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        let result = connect(&mut stream, &login);
        thread.join().unwrap();
        result
    }

    fn expect(stream: &mut impl Read, bytes: &[u8]) {
        let mut got = vec![0u8; bytes.len()];
        stream.read_exact(&mut got).unwrap();
        assert_eq!(got, bytes);
    }

    fn server_init(stream: &mut impl Write, name: &str) {
        stream.write_all(&[0x0d, 0x80, 0x08, 0xba]).unwrap(); // 3456 by 2234
        stream.write_all(&PixelFormat::RGBX.to_bytes()).unwrap();
        stream
            .write_all(&(name.len() as u32).to_be_bytes())
            .unwrap();
        stream.write_all(name.as_bytes()).unwrap();
    }

    /// The server's side of type 30 with the first test vector's numbers.
    /// Accepts one name and password and answers as a 3.8 server does.
    fn a_mac(stream: &mut std::net::TcpStream, username: &str, password: &str) {
        let v = &VECTORS[0];
        let (prime, private) = (hex(v.prime), hex(v.server_private));
        stream.write_all(b"RFB 003.889\n").unwrap();
        expect(stream, b"RFB 003.008\n");
        stream.write_all(&[3, 30, 33, 35]).unwrap();
        expect(stream, &[30]);
        stream.write_all(&v.generator.to_be_bytes()).unwrap();
        stream
            .write_all(&(prime.len() as u16).to_be_bytes())
            .unwrap();
        stream.write_all(&prime).unwrap();
        stream
            .write_all(&server_public(v.generator, &prime, &private))
            .unwrap();

        let mut credentials = [0u8; 128];
        stream.read_exact(&mut credentials).unwrap();
        let mut client_public = vec![0u8; prime.len()];
        stream.read_exact(&mut client_public).unwrap();
        let response = Response {
            credentials,
            client_public,
        };
        if server_reads(&prime, &private, &response) == (username.into(), password.into()) {
            stream.write_all(&[0, 0, 0, 0]).unwrap();
            expect(stream, &[1]);
            server_init(stream, "Ryan’s MacBook Pro");
        } else {
            stream.write_all(&[0, 0, 0, 1]).unwrap();
            stream.write_all(&[0, 0, 0, 6]).unwrap();
            stream.write_all(b"denied").unwrap();
        }
    }

    #[test]
    fn an_account_logs_in_to_a_mac() {
        let connected = against(
            |s| a_mac(s, "ryan", "hunter2"),
            Login::Account {
                username: "ryan",
                password: "hunter2",
            },
        )
        .unwrap();
        assert_eq!(connected.offer.server, ProtocolVersion::APPLE);
        assert_eq!(connected.security, SecurityType::APPLE_DH);
        assert_eq!(connected.init.name, "Ryan’s MacBook Pro");
        assert_eq!((connected.init.width, connected.init.height), (3456, 2234));
    }

    #[test]
    fn a_wrong_password_is_denied_with_the_servers_reason() {
        let result = against(
            |s| a_mac(s, "ryan", "hunter2"),
            Login::Account {
                username: "ryan",
                password: "hunter3",
            },
        );
        assert!(matches!(result, Err(ConnectError::Denied(reason)) if reason == "denied"));
    }

    #[test]
    fn a_denial_without_a_reason_is_still_a_denial() {
        let result = against(
            |s| {
                s.write_all(b"RFB 003.889\n").unwrap();
                expect(s, b"RFB 003.008\n");
                s.write_all(&[1, 30]).unwrap();
                expect(s, &[30]);
                let v = &VECTORS[0];
                let prime = hex(v.prime);
                s.write_all(&[0, 2, 0, prime.len() as u8]).unwrap();
                s.write_all(&prime).unwrap();
                s.write_all(&hex(v.server_public)).unwrap();
                let mut response = vec![0u8; 128 + prime.len()];
                s.read_exact(&mut response).unwrap();
                s.write_all(&[0, 0, 0, 1]).unwrap();
                // ...and hangs up.
            },
            Login::Account {
                username: "ryan",
                password: "x",
            },
        );
        assert!(matches!(result, Err(ConnectError::Denied(reason)) if reason.is_empty()));
    }

    #[test]
    fn a_mac_without_an_account_asks_for_one() {
        let result = against(
            |s| {
                s.write_all(b"RFB 003.889\n").unwrap();
                expect(s, b"RFB 003.008\n");
                s.write_all(&[3, 30, 33, 35]).unwrap();
            },
            Login::Anonymous,
        );
        assert!(matches!(result, Err(ConnectError::AccountRequired)));
    }

    #[test]
    fn a_server_with_only_unknown_logins_is_unsupported() {
        let result = against(
            |s| {
                s.write_all(b"RFB 003.889\n").unwrap();
                expect(s, b"RFB 003.008\n");
                s.write_all(&[2, 33, 35]).unwrap();
            },
            Login::Account {
                username: "ryan",
                password: "x",
            },
        );
        assert!(
            matches!(result, Err(ConnectError::Unsupported(types)) if types == [SecurityType(33), SecurityType(35)])
        );
    }

    #[test]
    fn a_server_with_no_login_is_entered_without_one() {
        let connected = against(
            |s| {
                s.write_all(b"RFB 003.008\n").unwrap();
                expect(s, b"RFB 003.008\n");
                s.write_all(&[2, 2, 1]).unwrap();
                expect(s, &[1]);
                s.write_all(&[0, 0, 0, 0]).unwrap();
                expect(s, &[1]);
                server_init(s, "x11");
            },
            Login::Anonymous,
        )
        .unwrap();
        assert_eq!(connected.security, SecurityType::NONE);
        assert_eq!(connected.init.format, PixelFormat::RGBX);
    }

    #[test]
    fn a_3_3_server_with_no_login_sends_no_result() {
        let connected = against(
            |s| {
                s.write_all(b"RFB 003.003\n").unwrap();
                expect(s, b"RFB 003.003\n");
                s.write_all(&[0, 0, 0, 1]).unwrap();
                expect(s, &[1]);
                server_init(s, "old");
            },
            Login::Anonymous,
        )
        .unwrap();
        assert_eq!(connected.init.name, "old");
    }

    #[test]
    fn a_refusal_is_reported_with_its_reason() {
        let result = against(
            |s| {
                s.write_all(b"RFB 003.008\n").unwrap();
                expect(s, b"RFB 003.008\n");
                s.write_all(&[0, 0, 0, 0, 4]).unwrap();
                s.write_all(b"busy").unwrap();
            },
            Login::Anonymous,
        );
        assert!(matches!(result, Err(ConnectError::Refused(reason)) if reason == "busy"));
    }
}
