// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Farscreen: a Windows client for macOS Screen Sharing.

mod viewer;

use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

use farscreen_rfb::{DEFAULT_PORT, ProtocolVersion, probe};

const USAGE: &str = "\
usage: farscreen                    open the viewer (a test pattern, for now)
       farscreen probe HOST[:PORT]  show what a server offers before login
       farscreen --version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => match viewer::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e),
        },
        ["--version" | "-V"] => {
            println!("farscreen {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["probe", target] => match probe_server(target) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(&e),
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn fail(error: &str) -> ExitCode {
    eprintln!("farscreen: {error}");
    ExitCode::FAILURE
}

/// Connects twice, answering once as an ordinary VNC client and once with the
/// server's own version, and prints the security types offered each time. A Mac
/// may show Apple's client more than it shows everyone else.
fn probe_server(target: &str) -> Result<(), String> {
    let address = if target.contains(':') {
        target.to_string()
    } else {
        format!("{target}:{DEFAULT_PORT}")
    };
    let connect = || -> Result<TcpStream, String> {
        let timeout = Duration::from_secs(5);
        let addr = address
            .to_socket_addrs()
            .map_err(|e| format!("{address}: {e}"))?
            .next()
            .ok_or_else(|| format!("{address}: no address"))?;
        let stream =
            TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("{address}: {e}"))?;
        stream.set_read_timeout(Some(timeout)).ok();
        Ok(stream)
    };

    let plain = probe(connect()?, None).map_err(|e| format!("{address}: {e}"))?;
    println!("{address} speaks RFB {}", plain.server);
    print_offer(&plain);
    if plain.server > ProtocolVersion::V3_8 {
        let echoed =
            probe(connect()?, Some(plain.server)).map_err(|e| format!("{address}: {e}"))?;
        print_offer(&echoed);
    }
    Ok(())
}

fn print_offer(offer: &farscreen_rfb::Offer) {
    println!("  answered with {}:", offer.client);
    match &offer.security {
        Ok(types) => {
            for t in types {
                println!("    security type {t}");
            }
        }
        Err(reason) => println!("    refused: {reason}"),
    }
}
