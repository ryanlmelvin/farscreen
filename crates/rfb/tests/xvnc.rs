// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The handshake against a real VNC server: TigerVNC's `Xvnc`, started for the test.
//!
//! Linux only. `Xvnc` must be installed (`tigervnc-standalone-server`).
#![cfg(target_os = "linux")]

use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use farscreen_rfb::{ProtocolVersion, SecurityType, probe};

/// An `Xvnc` that dies with the test.
struct Xvnc {
    child: Child,
    port: u16,
}

impl Xvnc {
    fn start(security: &str) -> Self {
        // A free port, and a display number derived from it so parallel tests
        // don't collide on the X socket.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let display = format!(":{}", 1000 + u32::from(port));
        let child = Command::new("Xvnc")
            .args([&display, "-rfbport", &port.to_string()])
            .args(["-localhost", "-SecurityTypes", security])
            .args(["-geometry", "640x480"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvnc is not installed: apt-get install tigervnc-standalone-server");
        Self { child, port }
    }

    fn connect(&self) -> TcpStream {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match TcpStream::connect(("127.0.0.1", self.port)) {
                Ok(stream) => return stream,
                Err(e) if Instant::now() > deadline => panic!("Xvnc never listened: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

impl Drop for Xvnc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn xvnc_offers_no_login_when_told_to() {
    let server = Xvnc::start("None");
    let offer = probe(server.connect(), None).unwrap();
    assert_eq!(offer.server, ProtocolVersion::V3_8);
    assert_eq!(offer.security, Ok(vec![SecurityType::NONE]));
}
