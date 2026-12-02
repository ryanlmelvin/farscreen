// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! A session with a remote screen: one thread reads the server and keeps a
//! shared picture of the screen current, and the window's thread reads that
//! picture and sends the keyboard and mouse.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use farscreen_rfb::{
    ConnectError, Connected, Event, Login, PixelFormat, Receiver, Rect, Sender, connect, encoding,
};

/// The remote screen as the window's thread sees it.
pub struct Screen {
    pub width: u16,
    pub height: u16,
    /// Rows from the top, four bytes a pixel: red, green, blue and a spare.
    pub pixels: Vec<u8>,
    /// What has changed since the window last took it.
    pub dirty: Vec<Rect>,
    /// Counts the changes of size, each of which starts a fresh `pixels`.
    pub generation: u64,
    /// Why the session ended, once it has.
    pub ended: Option<String>,
}

impl Screen {
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; usize::from(width) * usize::from(height) * 4],
            dirty: Vec::new(),
            generation: 0,
            ended: None,
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        }
    }

    fn mark(&mut self, rect: Rect) {
        self.dirty.push(rect);
        // A long list costs more to walk than one big upload: fall back to the
        // box around everything.
        if self.dirty.len() > 64 {
            let left = self.dirty.iter().map(|r| r.x).min().unwrap_or(0);
            let top = self.dirty.iter().map(|r| r.y).min().unwrap_or(0);
            let right = self.dirty.iter().map(|r| r.x + r.width).max().unwrap_or(0);
            let bottom = self.dirty.iter().map(|r| r.y + r.height).max().unwrap_or(0);
            self.dirty = vec![Rect {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
            }];
        }
    }
}

pub type SharedScreen = Arc<Mutex<Screen>>;

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A thread that panicked while holding the lock left data that is still
    // good enough to show and to report with.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The window's handle on a session.
pub struct Remote {
    pub screen: SharedScreen,
    /// The screen's name: for a Mac, the computer's name.
    pub name: String,
    sender: Arc<Mutex<Sender<TcpStream>>>,
}

impl Remote {
    /// The pointer's place on the remote screen and the buttons held.
    pub fn pointer(&self, buttons: u8, x: u16, y: u16) {
        // A failed write means the session is ending; the reading thread
        // reports why.
        let _ = lock(&self.sender).pointer(buttons, x, y);
    }

    pub fn key(&self, down: bool, keysym: u32) {
        let _ = lock(&self.sender).key(down, keysym);
    }
}

pub fn resolve(address: &str) -> Result<std::net::SocketAddr, String> {
    address
        .to_socket_addrs()
        .map_err(|e| format!("{address}: {e}"))?
        .next()
        .ok_or_else(|| format!("{address}: no address"))
}

/// An I/O error in words. Running out of time is reported by the system in a
/// way that says nothing ("resource temporarily unavailable" on Linux).
pub fn describe(error: &std::io::Error) -> String {
    use std::io::ErrorKind::{TimedOut, UnexpectedEof, WouldBlock};
    match error.kind() {
        WouldBlock | TimedOut => "the server stopped answering".into(),
        UnexpectedEof => "the server closed the connection".into(),
        _ => error.to_string(),
    }
}

/// Connects, with time limits that only last until the session is running.
pub fn dial(address: &str) -> Result<TcpStream, String> {
    let limit = Duration::from_secs(10);
    let stream = TcpStream::connect_timeout(&resolve(address)?, limit)
        .map_err(|e| format!("{address}: {}", describe(&e)))?;
    stream.set_read_timeout(Some(limit)).ok();
    stream.set_write_timeout(Some(limit)).ok();
    Ok(stream)
}

/// A session that has logged in and asked for its first whole screen.
struct Begun {
    name: String,
    width: u16,
    height: u16,
    sender: Sender<TcpStream>,
    receiver: Receiver<BufReader<TcpStream>>,
}

/// Connects, logs in, and asks for the whole screen in the chosen encodings.
fn begin(address: &str, login: &Login<'_>, options: &crate::Options) -> Result<Begun, String> {
    let started = Instant::now();
    let mut stream = dial(address)?;
    let Connected { security, init, .. } = connect(&mut stream, login).map_err(|e| match e {
        ConnectError::Io(e) => format!("{address}: {}", describe(&e)),
        other => format!("{address}: {other}"),
    })?;
    eprintln!(
        "logged in with security type {security}, {} ms after connecting",
        started.elapsed().as_millis()
    );
    eprintln!(
        "screen \"{}\": {} by {} pixels; the server's own format is {}",
        init.name, init.width, init.height, init.format
    );

    // Keystrokes and pointer moves are tiny and must not wait to be batched.
    // The time limits were for the login: a quiet screen sends nothing for as
    // long as it stays quiet.
    stream.set_nodelay(true).ok();
    stream.set_read_timeout(None).ok();
    stream.set_write_timeout(None).ok();
    let reader = stream.try_clone().map_err(|e| format!("{address}: {e}"))?;
    let mut sender = Sender::new(stream);
    let whole = Rect {
        x: 0,
        y: 0,
        width: init.width,
        height: init.height,
    };
    sender
        .set_pixel_format(&PixelFormat::RGBX)
        .and_then(|()| sender.set_encodings(&options.encodings))
        .and_then(|()| sender.request_update(false, whole))
        .map_err(|e| format!("{address}: {e}"))?;
    let receiver = Receiver::new(
        BufReader::with_capacity(256 * 1024, reader),
        init.width,
        init.height,
    )
    .map_err(|e| format!("{address}: {e}"))?;
    Ok(Begun {
        name: init.name,
        width: init.width,
        height: init.height,
        sender,
        receiver,
    })
}

/// Logs in, takes the screen once and reports on it, with no window: whether
/// the session works at all, apart from anything the display might do.
pub fn check(address: &str, login: &Login<'_>, options: &crate::Options) -> Result<(), String> {
    let mut begun = begin(address, login, options)?;
    let started = Instant::now();
    let pixels = usize::from(begun.width) * usize::from(begun.height);
    let mut covered = 0;
    let mut encodings = BTreeMap::new();
    while covered < pixels {
        match begun.receiver.receive() {
            Ok(Event::Update(update)) => {
                if update.resized {
                    return Err("the screen changed size during the check: run it again".into());
                }
                for painted in update.painted {
                    covered += usize::from(painted.rect.width) * usize::from(painted.rect.height);
                    *encodings.entry(painted.encoding).or_insert(0u32) += 1;
                }
            }
            Ok(_) => {}
            Err(e) => return Err(format!("{address}: {}", describe(&e))),
        }
    }
    let counts: Vec<String> = encodings
        .iter()
        .map(|(e, n)| format!("{n} in {}", encoding::name(*e)))
        .collect();
    let blank = begun
        .receiver
        .framebuffer()
        .pixels()
        .chunks_exact(4)
        .all(|p| p[..3] == [0, 0, 0]);
    println!(
        "received the whole screen in {} ms: rectangles: {}{}",
        started.elapsed().as_millis(),
        counts.join(", "),
        if blank { "; every pixel is black" } else { "" }
    );
    Ok(())
}

/// Logs in and starts the session. `wake` is called, from another thread,
/// whenever the shared screen has something new for the window.
pub fn open(
    address: &str,
    login: &Login<'_>,
    options: &crate::Options,
    wake: impl Fn() + Send + 'static,
) -> Result<Remote, String> {
    let verbose = options.verbose;
    let Begun {
        name,
        width,
        height,
        sender,
        mut receiver,
    } = begin(address, login, options)?;
    let screen = Arc::new(Mutex::new(Screen::new(width, height)));
    let sender = Arc::new(Mutex::new(sender));

    let (shared, requests) = (screen.clone(), sender.clone());
    std::thread::Builder::new()
        .name("remote screen".into())
        .spawn(move || {
            let ended = read_loop(&mut receiver, &shared, &requests, verbose, &wake);
            eprintln!("the session ended: {ended}");
            lock(&shared).ended = Some(ended);
            wake();
        })
        .map_err(|e| format!("could not start the session thread: {e}"))?;

    Ok(Remote {
        screen,
        name,
        sender,
    })
}

/// Applies the server's messages until the session ends, and says why it did.
fn read_loop(
    receiver: &mut Receiver<BufReader<TcpStream>>,
    shared: &SharedScreen,
    sender: &Mutex<Sender<TcpStream>>,
    verbose: bool,
    wake: &impl Fn(),
) -> String {
    let mut seen = BTreeSet::new();
    let mut updates = 0u64;
    loop {
        let update = match receiver.receive() {
            Ok(Event::Update(update)) => update,
            // Not acted on yet: the beep and the Mac's clipboard.
            Ok(Event::Bell) => continue,
            Ok(Event::Clipboard(text)) => {
                if verbose {
                    eprintln!(
                        "the server's clipboard: {} characters",
                        text.chars().count()
                    );
                }
                continue;
            }
            Err(e) => return describe(&e),
        };

        let fb = receiver.framebuffer();
        {
            let mut screen = lock(shared);
            if update.resized {
                eprintln!("the screen is now {} by {} pixels", fb.width(), fb.height());
                let generation = screen.generation + 1;
                *screen = Screen::new(fb.width(), fb.height());
                screen.generation = generation;
            }
            let stride = usize::from(screen.width) * 4;
            for painted in &update.painted {
                let rect = painted.rect;
                for y in rect.y..rect.y + rect.height {
                    let start = usize::from(y) * stride + usize::from(rect.x) * 4;
                    let row = fb.row(rect.x, y, rect.width);
                    screen.pixels[start..start + row.len()].copy_from_slice(row);
                }
                screen.mark(rect);
            }
            if update.resized {
                let bounds = screen.bounds();
                screen.dirty = vec![bounds];
            }
        }
        wake();

        updates += 1;
        for painted in &update.painted {
            if seen.insert(painted.encoding) {
                eprintln!(
                    "first rectangle in encoding {} ({})",
                    painted.encoding,
                    encoding::name(painted.encoding)
                );
            }
        }
        if verbose {
            let pixels: usize = update
                .painted
                .iter()
                .map(|p| usize::from(p.rect.width) * usize::from(p.rect.height))
                .sum();
            eprintln!(
                "update {updates}: {} rectangles, {pixels} pixels",
                update.painted.len()
            );
        }

        // Ask for whatever changes next; after a change of size, for everything.
        let whole = Rect {
            x: 0,
            y: 0,
            width: fb.width(),
            height: fb.height(),
        };
        if let Err(e) = lock(sender).request_update(!update.resized, whole) {
            return e.to_string();
        }
    }
}
