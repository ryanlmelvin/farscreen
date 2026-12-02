// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Farscreen: a Windows client for macOS Screen Sharing.

mod capture;
mod keys;
mod remote;
mod viewer;
#[cfg(windows)]
mod winkeys;

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use farscreen_rfb::{
    ConnectError, DEFAULT_PORT, Login, ProtocolVersion, SecurityType, encoding, probe,
};

use crate::keys::Layout;

const USAGE: &str = "\
usage: farscreen [OPTIONS] [[USER@]HOST[:PORT]]   see and control a Mac's screen
       farscreen [OPTIONS] check [USER@]HOST[:PORT]
                                                  log in and take the screen once, with
                                                  no window, and report how it went
       farscreen probe HOST[:PORT]                show what a server offers before login
       farscreen --test-pattern                   open the viewer on a test pattern
       farscreen --version

With no Mac named, Farscreen asks for one. It asks for the account's name and
password too, unless FARSCREEN_USER and FARSCREEN_PASSWORD hold them.

The Windows key is the Mac's Command key and Alt is its Option key. While the
viewer has the focus, the Windows key and what is pressed with it go to the Mac
and not to Windows.

options:
  --alt-is-command   Alt acts as Command and the Windows key as Option. Alt+Tab,
                     Alt+Esc and Alt+Space then go to the Mac as well.
  --no-key-capture   leave the Windows key and its shortcuts to Windows
  --only ENCODING    ask for the screen in one encoding alone: zrle, hextile or
                     raw. For telling a fault in one decoder from anything else.
  --verbose          log every screen update";

fn main() -> ExitCode {
    let mut options = Options {
        layout: Layout::default(),
        capture_keys: true,
        verbose: false,
        encodings: vec![
            encoding::ZRLE,
            encoding::HEXTILE,
            encoding::COPY_RECT,
            encoding::RAW,
            encoding::DESKTOP_SIZE,
        ],
    };
    let mut words = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--alt-is-command" => options.layout.alt_is_command = true,
            "--no-key-capture" => options.capture_keys = false,
            "--verbose" => options.verbose = true,
            "--only" => {
                let only = match args.next().as_deref() {
                    Some("zrle") => encoding::ZRLE,
                    Some("hextile") => encoding::HEXTILE,
                    Some("raw") => encoding::RAW,
                    _ => {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    }
                };
                // Raw is always allowed to a server, named or not.
                options.encodings = vec![only, encoding::RAW, encoding::DESKTOP_SIZE];
                options.encodings.dedup();
            }
            _ => words.push(arg),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["--version" | "-V"] => {
            println!("farscreen {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--test-pattern"] => test_pattern(&options),
        ["probe", target] => probe_server(target),
        ["check", target] => connect(target, &options, false),
        [target] if !target.starts_with('-') => connect(target, &options, true),
        // Started with nothing to go on, as by a double click: ask, and keep
        // the console open at the end so what happened can be read.
        [] => {
            let result = ask("Mac to connect to (name or address): ")
                .and_then(|target| connect(&target, &options, true));
            if let Err(error) = &result {
                eprintln!("farscreen: {error}");
            }
            eprint!("Press Enter to close.");
            let _ = std::io::stdin().lock().read_line(&mut String::new());
            return if result.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("farscreen: {error}");
            ExitCode::FAILURE
        }
    }
}

/// What the command line chose.
struct Options {
    layout: Layout,
    /// Take the Windows key and the shortcuts under Command from Windows.
    capture_keys: bool,
    verbose: bool,
    /// The encodings to ask the server for, the preferred one first.
    encodings: Vec<i32>,
}

/// One line typed at the console.
fn ask(prompt: &str) -> Result<String, String> {
    eprint!("{prompt}");
    std::io::stderr().flush().ok();
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| format!("could not read the console: {e}"))?;
    match line.trim() {
        "" => Err("nothing was typed".into()),
        answer => Ok(answer.to_string()),
    }
}

/// `HOST` or `HOST:PORT` as an address to connect to.
fn address(host: &str) -> String {
    // A bare IPv6 address in brackets has colons but no port.
    if host.contains(':') && !host.ends_with(']') {
        host.to_string()
    } else {
        format!("{host}:{DEFAULT_PORT}")
    }
}

impl Options {
    fn viewer(&self) -> viewer::Settings {
        viewer::Settings {
            layout: self.layout,
            capture_keys: self.capture_keys,
            verbose: self.verbose,
        }
    }
}

fn test_pattern(options: &Options) -> Result<(), String> {
    let screen = Arc::new(Mutex::new(viewer::test_pattern(1728, 1117)));
    viewer::run(
        viewer::event_loop()?,
        screen,
        None,
        "Farscreen".into(),
        options.viewer(),
    )
}

/// Logs in to `[USER@]HOST[:PORT]` and shows its screen until the window
/// closes; or, with no `window`, takes the screen once and reports.
fn connect(target: &str, options: &Options, window: bool) -> Result<(), String> {
    let (user, host) = match target.rsplit_once('@') {
        Some((user, host)) => (Some(user.to_string()), host),
        None => (None, target),
    };
    let address = address(host);

    // A first, short connection to learn what login the server wants, so the
    // real one is not kept waiting while a password is typed.
    let offer = probe(remote::dial(&address)?, None)
        .map_err(|e| format!("{address}: {}", remote::describe(&e)))?;
    eprintln!("{address} speaks RFB {}", offer.server);
    let types = offer
        .security
        .map_err(|reason| format!("{address} refused the connection: {reason}"))?;

    let account;
    let login = if types.contains(&SecurityType::NONE) {
        Login::Anonymous
    } else if types.contains(&SecurityType::APPLE_DH) {
        let username = match user.or_else(|| std::env::var("FARSCREEN_USER").ok()) {
            Some(user) => user,
            None => ask("Account name on the Mac: ")?,
        };
        let password = match std::env::var("FARSCREEN_PASSWORD") {
            Ok(password) => password,
            Err(_) => rpassword::prompt_password(format!("Password for {username}: "))
                .map_err(|e| format!("could not read the password: {e}"))?,
        };
        account = (username, password);
        Login::Account {
            username: &account.0,
            password: &account.1,
        }
    } else {
        return Err(format!("{address}: {}", ConnectError::Unsupported(types)));
    };

    if !window {
        return remote::check(&address, &login, options);
    }
    let event_loop = viewer::event_loop()?;
    let proxy = event_loop.create_proxy();
    let remote = remote::open(&address, &login, options, move || {
        // The window closing first is no failure.
        let _ = proxy.send_event(viewer::Wake::Screen);
    })?;
    let title = if remote.name.is_empty() {
        host.to_string()
    } else {
        remote.name.clone()
    };
    let screen = remote.screen.clone();
    viewer::run(event_loop, screen, Some(remote), title, options.viewer())
}

/// Connects twice, answering once as an ordinary VNC client and once with the
/// server's own version, and prints the security types offered each time. A Mac
/// may show Apple's client more than it shows everyone else.
fn probe_server(target: &str) -> Result<(), String> {
    let address = address(target);
    let plain = probe(remote::dial(&address)?, None)
        .map_err(|e| format!("{address}: {}", remote::describe(&e)))?;
    println!("{address} speaks RFB {}", plain.server);
    print_offer(&plain);
    if plain.server > ProtocolVersion::V3_8 {
        let echoed = probe(remote::dial(&address)?, Some(plain.server))
            .map_err(|e| format!("{address}: {}", remote::describe(&e)))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_without_a_port_gets_the_screen_sharing_port() {
        assert_eq!(address("mac.local"), "mac.local:5900");
        assert_eq!(address("10.0.0.5:5901"), "10.0.0.5:5901");
        assert_eq!(address("[fe80::1]"), "[fe80::1]:5900");
        assert_eq!(address("[fe80::1]:5901"), "[fe80::1]:5901");
    }
}
