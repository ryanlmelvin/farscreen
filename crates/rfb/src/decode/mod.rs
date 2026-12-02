// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The encodings a rectangle of an update can arrive in. Every decoder assumes
//! the pixel format [`crate::PixelFormat::RGBX`], which the client asks for
//! before it asks for any pixels.

pub(crate) mod hextile;
pub(crate) mod zrle;

use std::io::{self, Read};

use crate::framebuffer::{Framebuffer, Rect};
use crate::wire::{invalid, read_u16};

/// Raw: every pixel, row by row.
pub(crate) fn raw(reader: &mut impl Read, fb: &mut Framebuffer, rect: Rect) -> io::Result<()> {
    for y in rect.y..rect.y + rect.height {
        reader.read_exact(fb.row_mut(rect.x, y, rect.width))?;
    }
    Ok(())
}

/// CopyRect: the pixels are already on the screen, somewhere else.
pub(crate) fn copy_rect(
    reader: &mut impl Read,
    fb: &mut Framebuffer,
    rect: Rect,
) -> io::Result<()> {
    let (from_x, from_y) = (read_u16(reader)?, read_u16(reader)?);
    let source = Rect {
        x: from_x,
        y: from_y,
        ..rect
    };
    if !fb.contains(source) {
        return Err(invalid("a copy from outside the screen"));
    }
    fb.copy(from_x, from_y, rect);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_fills_its_rectangle_and_nothing_else() {
        let mut fb = Framebuffer::new(4, 3).unwrap();
        let rect = Rect {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        };
        let data: Vec<u8> = (1..=16).collect();
        raw(&mut &data[..], &mut fb, rect).unwrap();
        assert_eq!(fb.row(0, 0, 4), [0; 16]);
        assert_eq!(
            fb.row(0, 1, 4),
            [0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0]
        );
        assert_eq!(fb.row(1, 2, 2), [9, 10, 11, 12, 13, 14, 15, 16]);
    }

    #[test]
    fn a_copy_from_off_the_screen_is_an_error() {
        let mut fb = Framebuffer::new(4, 4).unwrap();
        let rect = Rect {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
        };
        assert!(copy_rect(&mut &[0u8, 3, 0, 0][..], &mut fb, rect).is_err());
        assert!(copy_rect(&mut &[0u8, 2, 0, 2][..], &mut fb, rect).is_ok());
    }
}
