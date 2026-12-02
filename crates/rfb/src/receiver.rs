// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! What the server says once a session has begun, decoded onto a framebuffer.

use std::io::{self, Read};

use crate::decode::{self, zrle::Zrle};
use crate::framebuffer::{Framebuffer, Rect};
use crate::messages::encoding;
use crate::wire::{invalid, read_i32, read_text, read_u8, read_u16};

/// One thing the server said.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// Part of the screen changed.
    Update(Update),
    /// The Mac beeped.
    Bell,
    /// The server's clipboard now holds this text.
    Clipboard(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Update {
    /// The screen changed size: the framebuffer is a new, blank one of the new
    /// size, and `painted` holds only what was drawn on it since.
    pub resized: bool,
    pub painted: Vec<Painted>,
}

/// A rectangle the update drew, and the encoding it came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Painted {
    pub rect: Rect,
    pub encoding: i32,
}

/// The server's side of a session, read from `reader`.
pub struct Receiver<R: Read> {
    reader: R,
    framebuffer: Framebuffer,
    zrle: Zrle,
}

impl<R: Read> Receiver<R> {
    /// `width` and `height` are the screen's, from the server's ServerInit.
    pub fn new(reader: R, width: u16, height: u16) -> io::Result<Self> {
        Ok(Self {
            reader,
            framebuffer: Framebuffer::new(width, height)?,
            zrle: Zrle::new(),
        })
    }

    /// The screen as the updates so far have left it.
    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    /// Waits for the server's next message and applies it.
    pub fn receive(&mut self) -> io::Result<Event> {
        loop {
            match read_u8(&mut self.reader)? {
                0 => return self.update().map(Event::Update),
                // SetColourMapEntries: for colour-mapped formats, which this
                // client never asks for. Read past it.
                1 => {
                    read_u8(&mut self.reader)?;
                    read_u16(&mut self.reader)?;
                    let colours = u64::from(read_u16(&mut self.reader)?);
                    io::copy(&mut (&mut self.reader).take(colours * 6), &mut io::sink())?;
                }
                2 => return Ok(Event::Bell),
                // ServerCutText: three bytes of padding, then Latin-1 text.
                3 => {
                    for _ in 0..3 {
                        read_u8(&mut self.reader)?;
                    }
                    let text = read_text(&mut self.reader, 1 << 20)?;
                    return Ok(Event::Clipboard(text.into_iter().map(char::from).collect()));
                }
                other => {
                    return Err(invalid(format!(
                        "a message of type {other}, which this client does not know"
                    )));
                }
            }
        }
    }

    fn update(&mut self) -> io::Result<Update> {
        read_u8(&mut self.reader)?;
        let count = read_u16(&mut self.reader)?;
        let mut update = Update::default();
        for _ in 0..count {
            let rect = Rect {
                x: read_u16(&mut self.reader)?,
                y: read_u16(&mut self.reader)?,
                width: read_u16(&mut self.reader)?,
                height: read_u16(&mut self.reader)?,
            };
            let encoding = read_i32(&mut self.reader)?;
            if encoding == encoding::DESKTOP_SIZE {
                self.framebuffer = Framebuffer::new(rect.width, rect.height)?;
                update.resized = true;
                update.painted.clear();
                continue;
            }
            if !self.framebuffer.contains(rect) {
                return Err(invalid(format!(
                    "an update at {},{} of {} by {}, outside the screen",
                    rect.x, rect.y, rect.width, rect.height
                )));
            }
            let (reader, fb) = (&mut self.reader, &mut self.framebuffer);
            match encoding {
                encoding::RAW => decode::raw(reader, fb, rect)?,
                encoding::COPY_RECT => decode::copy_rect(reader, fb, rect)?,
                encoding::HEXTILE => decode::hextile::decode(reader, fb, rect)?,
                encoding::ZRLE => self.zrle.decode(reader, fb, rect)?,
                other => {
                    return Err(invalid(format!(
                        "an update in encoding {other}, which this client did not ask for"
                    )));
                }
            }
            update.painted.push(Painted { rect, encoding });
        }
        Ok(update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn header(r: Rect, encoding: i32) -> Vec<u8> {
        let mut bytes = Vec::new();
        for n in [r.x, r.y, r.width, r.height] {
            bytes.extend_from_slice(&n.to_be_bytes());
        }
        bytes.extend_from_slice(&encoding.to_be_bytes());
        bytes
    }

    #[test]
    fn an_update_paints_its_rectangles_in_order() {
        let mut wire = vec![0, 0, 0, 2];
        wire.extend(header(rect(0, 0, 1, 1), encoding::RAW));
        wire.extend([1, 2, 3, 4]);
        wire.extend(header(rect(1, 0, 1, 1), encoding::COPY_RECT));
        wire.extend([0, 0, 0, 0]);
        let mut receiver = Receiver::new(&wire[..], 2, 1).unwrap();
        let Event::Update(update) = receiver.receive().unwrap() else {
            panic!("not an update");
        };
        assert!(!update.resized);
        assert_eq!(update.painted.len(), 2);
        assert_eq!(update.painted[1].encoding, encoding::COPY_RECT);
        assert_eq!(receiver.framebuffer().pixels(), [1, 2, 3, 4, 1, 2, 3, 4]);
    }

    #[test]
    fn a_new_desktop_size_replaces_the_framebuffer() {
        let mut wire = vec![0, 0, 0, 2];
        wire.extend(header(rect(0, 0, 3, 2), encoding::DESKTOP_SIZE));
        wire.extend(header(rect(2, 1, 1, 1), encoding::RAW));
        wire.extend([9, 9, 9, 9]);
        let mut receiver = Receiver::new(&wire[..], 1, 1).unwrap();
        let Event::Update(update) = receiver.receive().unwrap() else {
            panic!("not an update");
        };
        assert!(update.resized);
        assert_eq!(update.painted.len(), 1);
        let fb = receiver.framebuffer();
        assert_eq!((fb.width(), fb.height()), (3, 2));
        assert_eq!(fb.row(2, 1, 1), [9, 9, 9, 9]);
    }

    #[test]
    fn the_other_messages_are_read_whole() {
        let mut wire = vec![1, 0, 0, 0, 0, 1, 1, 2, 3, 4, 5, 6]; // one colour map entry
        wire.extend([2]); // bell
        wire.extend([3, 0, 0, 0, 0, 0, 0, 4, b'c', b'a', b'f', 0xe9]); // "café" in Latin-1
        let mut receiver = Receiver::new(&wire[..], 1, 1).unwrap();
        assert_eq!(receiver.receive().unwrap(), Event::Bell);
        assert_eq!(
            receiver.receive().unwrap(),
            Event::Clipboard("café".to_string())
        );
    }

    #[test]
    fn what_the_client_cannot_read_is_an_error() {
        // A rectangle off the screen, an encoding never asked for, an unknown message.
        let mut off = vec![0, 0, 0, 1];
        off.extend(header(rect(1, 0, 1, 1), encoding::RAW));
        let mut tight = vec![0, 0, 0, 1];
        tight.extend(header(rect(0, 0, 1, 1), 7));
        for wire in [off, tight, vec![250]] {
            let mut receiver = Receiver::new(&wire[..], 1, 1).unwrap();
            assert_eq!(
                receiver.receive().unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
