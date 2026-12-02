// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Sessions against a real VNC server: TigerVNC's `Xvnc`, started for each test.
//!
//! Linux only. Needs `Xvnc` (`tigervnc-standalone-server`), `xdotool`, and
//! ImageMagick's `convert` and `display` to put a known picture on the screen.
#![cfg(target_os = "linux")]

use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use farscreen_rfb::{
    Event, Login, PixelFormat, ProtocolVersion, Receiver, Rect, SecurityType, Sender, button,
    connect, encoding, probe,
};

const WIDTH: u16 = 640;
const HEIGHT: u16 = 480;

/// An `Xvnc` that dies with the test.
struct Xvnc {
    child: Child,
    port: u16,
    display: String,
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
            .args(["-geometry", &format!("{WIDTH}x{HEIGHT}"), "-depth", "24"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvnc is not installed: apt-get install tigervnc-standalone-server");
        Self {
            child,
            port,
            display,
        }
    }

    fn connect(&self) -> TcpStream {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match TcpStream::connect(("127.0.0.1", self.port)) {
                Ok(stream) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(20)))
                        .unwrap();
                    return stream;
                }
                Err(e) if Instant::now() > deadline => panic!("Xvnc never listened: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// Runs an X program on this server's display and waits for it.
    fn run(&self, program: &str, args: &[&str]) -> String {
        let output = Command::new(program)
            .args(args)
            .env("DISPLAY", &self.display)
            .output()
            .unwrap_or_else(|e| panic!("{program} is not installed: {e}"));
        assert!(
            output.status.success(),
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Paints the root window with a picture that has something for every kind
    /// of tile: noise, a two-colour check, a smooth ramp, flat colour and thin
    /// lines. Returns the picture's pixels, three bytes each.
    fn show_picture(&self) -> Vec<u8> {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("xvnc-{}", self.port));
        std::fs::create_dir_all(&dir).unwrap();
        let (png, rgb) = (dir.join("screen.png"), dir.join("screen.rgb"));
        let (png, rgb) = (png.to_str().unwrap(), rgb.to_str().unwrap());
        let made = Command::new("convert")
            .args(["-seed", "7", "-size", "320x240"])
            .args([
                "(",
                "plasma:fractal",
                "pattern:checkerboard",
                "+append",
                ")",
            ])
            .args(["(", "gradient:red-blue", "xc:#336699", "+append", ")"])
            .args(["-append", "-depth", "8", "-alpha", "off"])
            .args(["-stroke", "white", "-fill", "none"])
            .args(["-draw", "line 330,250 630,470 circle 480,360 480,300"])
            .args(["-stroke", "#ffcc00", "-draw", "rectangle 340,260 400,300"])
            .args(["+antialias", "+repage", "-type", "TrueColor", png])
            .status()
            .expect("ImageMagick's convert is not installed");
        assert!(made.success(), "convert could not make the test picture");
        self.connect(); // wait until the server is up
        // `display` exits with 1 even when it has painted the root window, so
        // its status says nothing. The test that compares the screen with the
        // picture is what shows it worked.
        Command::new("display")
            .args(["-window", "root", png])
            .env("DISPLAY", &self.display)
            .stderr(Stdio::null())
            .status()
            .expect("ImageMagick's display is not installed");
        let raw = Command::new("convert")
            .args([png, "-depth", "8", &format!("rgb:{rgb}")])
            .status()
            .unwrap();
        assert!(raw.success());
        let pixels = std::fs::read(rgb).unwrap();
        assert_eq!(pixels.len(), usize::from(WIDTH) * usize::from(HEIGHT) * 3);
        pixels
    }
}

impl Drop for Xvnc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn full_screen() -> Rect {
    Rect {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    }
}

/// Opens a session and asks for the whole screen in `preferred` (with Raw to
/// fall back on). Returns the screen's pixels, three bytes each, and the
/// encodings its rectangles came in.
fn fetch_screen(server: &Xvnc, preferred: i32) -> (Vec<u8>, Vec<i32>) {
    let mut stream = server.connect();
    let connected = connect(&mut stream, &Login::Anonymous).unwrap();
    assert_eq!(
        (connected.init.width, connected.init.height),
        (WIDTH, HEIGHT)
    );
    let mut sender = Sender::new(stream.try_clone().unwrap());
    let mut receiver = Receiver::new(std::io::BufReader::new(stream), WIDTH, HEIGHT).unwrap();
    sender.set_pixel_format(&PixelFormat::RGBX).unwrap();
    sender.set_encodings(&[preferred, encoding::RAW]).unwrap();
    sender.request_update(false, full_screen()).unwrap();

    // The first update to a request that is not incremental holds the screen.
    let mut encodings = Vec::new();
    let mut covered = 0usize;
    while covered < usize::from(WIDTH) * usize::from(HEIGHT) {
        if let Event::Update(update) = receiver.receive().unwrap() {
            for painted in update.painted {
                covered += usize::from(painted.rect.width) * usize::from(painted.rect.height);
                encodings.push(painted.encoding);
            }
        }
    }
    let rgb = receiver
        .framebuffer()
        .pixels()
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    (rgb, encodings)
}

/// Where two pictures first differ, for a failure worth reading.
fn first_difference(got: &[u8], want: &[u8]) -> Option<String> {
    let at = got.iter().zip(want).position(|(a, b)| a != b)? / 3;
    let (x, y) = (at % usize::from(WIDTH), at / usize::from(WIDTH));
    Some(format!(
        "pixel {x},{y} is {:?}, not {:?}",
        &got[at * 3..at * 3 + 3],
        &want[at * 3..at * 3 + 3]
    ))
}

#[test]
fn xvnc_offers_no_login_when_told_to() {
    let server = Xvnc::start("None");
    let offer = probe(server.connect(), None).unwrap();
    assert_eq!(offer.server, ProtocolVersion::V3_8);
    assert_eq!(offer.security, Ok(vec![SecurityType::NONE]));
}

#[test]
fn every_encoding_shows_the_picture_on_the_screen() {
    let server = Xvnc::start("None");
    let picture = server.show_picture();
    for preferred in [encoding::RAW, encoding::HEXTILE, encoding::ZRLE] {
        let name = encoding::name(preferred);
        let (screen, encodings) = fetch_screen(&server, preferred);
        // The server must have used the encoding under test, or the test
        // proves nothing about it.
        assert!(
            encodings.contains(&preferred),
            "asked for {name}, got encodings {encodings:?}"
        );
        assert_eq!(first_difference(&screen, &picture), None, "decoding {name}");
    }
}

#[test]
fn the_pointer_arrives_where_it_was_sent() {
    let server = Xvnc::start("None");
    let mut stream = server.connect();
    connect(&mut stream, &Login::Anonymous).unwrap();
    let mut sender = Sender::new(stream.try_clone().unwrap());
    sender.pointer(0, 123, 45).unwrap();
    sender.pointer(button::LEFT, 321, 234).unwrap();
    sender.pointer(0, 321, 234).unwrap();

    // The server handles events in its own time: ask until it has.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let location = server.run("xdotool", &["getmouselocation"]);
        if location.starts_with("x:321 y:234 ") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the pointer is at {location:?}, not 321,234"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
