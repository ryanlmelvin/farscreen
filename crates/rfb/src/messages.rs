// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! What the client says once a session has begun.

use std::io::{self, Write};

use crate::framebuffer::Rect;
use crate::pixel::PixelFormat;

/// The numbers that name an encoding in SetEncodings and in an update.
pub mod encoding {
    pub const RAW: i32 = 0;
    pub const COPY_RECT: i32 = 1;
    pub const HEXTILE: i32 = 5;
    pub const ZRLE: i32 = 16;
    /// A pseudo-encoding: the server may tell the client the screen changed size.
    pub const DESKTOP_SIZE: i32 = -223;

    pub fn name(encoding: i32) -> &'static str {
        match encoding {
            RAW => "Raw",
            COPY_RECT => "CopyRect",
            HEXTILE => "Hextile",
            ZRLE => "ZRLE",
            DESKTOP_SIZE => "DesktopSize",
            _ => "unknown",
        }
    }
}

/// Bits of a pointer event's button mask.
pub mod button {
    pub const LEFT: u8 = 1;
    pub const MIDDLE: u8 = 1 << 1;
    pub const RIGHT: u8 = 1 << 2;
    pub const WHEEL_UP: u8 = 1 << 3;
    pub const WHEEL_DOWN: u8 = 1 << 4;
    pub const WHEEL_LEFT: u8 = 1 << 5;
    pub const WHEEL_RIGHT: u8 = 1 << 6;
}

/// The client's side of a session. Each message goes out in one write, so
/// two threads sharing a `Sender` behind a lock never interleave theirs.
pub struct Sender<W: Write> {
    writer: W,
}

impl<W: Write> Sender<W> {
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        self.writer.write_all(message)?;
        self.writer.flush()
    }

    pub fn set_pixel_format(&mut self, format: &PixelFormat) -> io::Result<()> {
        let mut message = vec![0, 0, 0, 0];
        message.extend_from_slice(&format.to_bytes());
        self.send(&message)
    }

    /// The encodings the client can take, the one it likes best first.
    pub fn set_encodings(&mut self, encodings: &[i32]) -> io::Result<()> {
        let mut message = vec![2, 0];
        message.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
        for encoding in encodings {
            message.extend_from_slice(&encoding.to_be_bytes());
        }
        self.send(&message)
    }

    /// Asks for `rect`: all of it, or with `incremental` only what has changed
    /// since the last update, whenever that next happens.
    pub fn request_update(&mut self, incremental: bool, rect: Rect) -> io::Result<()> {
        let mut message = vec![3, u8::from(incremental)];
        for n in [rect.x, rect.y, rect.width, rect.height] {
            message.extend_from_slice(&n.to_be_bytes());
        }
        self.send(&message)
    }

    /// A key going down or coming up, named by its X11 keysym.
    pub fn key(&mut self, down: bool, keysym: u32) -> io::Result<()> {
        let mut message = vec![4, u8::from(down), 0, 0];
        message.extend_from_slice(&keysym.to_be_bytes());
        self.send(&message)
    }

    /// Where the pointer is and which buttons are held (see [`button`]).
    pub fn pointer(&mut self, buttons: u8, x: u16, y: u16) -> io::Result<()> {
        let mut message = vec![5, buttons];
        message.extend_from_slice(&x.to_be_bytes());
        message.extend_from_slice(&y.to_be_bytes());
        self.send(&message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(f: impl FnOnce(&mut Sender<&mut Vec<u8>>) -> io::Result<()>) -> Vec<u8> {
        let mut bytes = Vec::new();
        f(&mut Sender::new(&mut bytes)).unwrap();
        bytes
    }

    #[test]
    fn messages_have_the_layout_of_the_specification() {
        assert_eq!(
            sent(|s| s.set_pixel_format(&PixelFormat::RGBX)),
            [
                0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0
            ]
        );
        assert_eq!(
            sent(|s| s.set_encodings(&[encoding::ZRLE, encoding::DESKTOP_SIZE])),
            [2, 0, 0, 2, 0, 0, 0, 16, 0xff, 0xff, 0xff, 0x21]
        );
        let rect = Rect {
            x: 1,
            y: 2,
            width: 0x0d80,
            height: 0x08ba,
        };
        assert_eq!(
            sent(|s| s.request_update(true, rect)),
            [3, 1, 0, 1, 0, 2, 0x0d, 0x80, 0x08, 0xba]
        );
        assert_eq!(
            sent(|s| s.key(true, 0xffe3)),
            [4, 1, 0, 0, 0, 0, 0xff, 0xe3]
        );
        assert_eq!(
            sent(|s| s.pointer(button::LEFT | button::RIGHT, 300, 5)),
            [5, 5, 1, 44, 0, 5]
        );
    }
}
