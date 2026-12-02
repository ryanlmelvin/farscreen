// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The remote screen's pixels, as the decoders leave them.

use std::io;

use crate::wire::invalid;

/// A rectangle of the screen, in pixels from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

/// The whole screen: rows from the top, four bytes a pixel in the order red,
/// green, blue and one spare byte whose value means nothing.
pub struct Framebuffer {
    width: u16,
    height: u16,
    pixels: Vec<u8>,
}

impl Framebuffer {
    /// More pixels than any arrangement of displays has, and few enough that a
    /// server cannot make the client allocate without limit.
    const MOST_PIXELS: usize = 128 * 1024 * 1024;

    pub fn new(width: u16, height: u16) -> io::Result<Self> {
        let pixels = usize::from(width) * usize::from(height);
        if pixels == 0 || pixels > Self::MOST_PIXELS {
            return Err(invalid(format!("a screen of {width} by {height} pixels")));
        }
        Ok(Self {
            width,
            height,
            pixels: vec![0; pixels * 4],
        })
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn bounds(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        }
    }

    pub fn contains(&self, rect: Rect) -> bool {
        u32::from(rect.x) + u32::from(rect.width) <= u32::from(self.width)
            && u32::from(rect.y) + u32::from(rect.height) <= u32::from(self.height)
    }

    fn offset(&self, x: u16, y: u16) -> usize {
        (usize::from(y) * usize::from(self.width) + usize::from(x)) * 4
    }

    /// `width` pixels of row `y`, starting at column `x`.
    pub fn row(&self, x: u16, y: u16, width: u16) -> &[u8] {
        let start = self.offset(x, y);
        &self.pixels[start..start + usize::from(width) * 4]
    }

    pub(crate) fn row_mut(&mut self, x: u16, y: u16, width: u16) -> &mut [u8] {
        let start = self.offset(x, y);
        &mut self.pixels[start..start + usize::from(width) * 4]
    }

    pub(crate) fn fill(&mut self, rect: Rect, colour: [u8; 4]) {
        for y in rect.y..rect.y + rect.height {
            for pixel in self.row_mut(rect.x, y, rect.width).chunks_exact_mut(4) {
                pixel.copy_from_slice(&colour);
            }
        }
    }

    /// Copies a block of the screen onto `to`, which may overlap it.
    pub(crate) fn copy(&mut self, from_x: u16, from_y: u16, to: Rect) {
        let bytes = usize::from(to.width) * 4;
        let mut row = |i: u16| {
            let from = self.offset(from_x, from_y + i);
            let dest = self.offset(to.x, to.y + i);
            self.pixels.copy_within(from..from + bytes, dest);
        };
        // Moving down: copy the bottom rows first, before they are overwritten.
        if from_y < to.y {
            (0..to.height).rev().for_each(&mut row);
        } else {
            (0..to.height).for_each(&mut row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(width: u16, height: u16) -> Framebuffer {
        let mut fb = Framebuffer::new(width, height).unwrap();
        for (i, pixel) in fb.pixels.chunks_exact_mut(4).enumerate() {
            pixel.copy_from_slice(&[i as u8, (i >> 8) as u8, 0, 0]);
        }
        fb
    }

    fn at(fb: &Framebuffer, x: u16, y: u16) -> u8 {
        fb.row(x, y, 1)[0]
    }

    #[test]
    fn an_empty_or_absurd_screen_is_refused() {
        assert!(Framebuffer::new(0, 10).is_err());
        assert!(Framebuffer::new(65535, 65535).is_err());
        assert!(Framebuffer::new(6016, 3384).is_ok());
    }

    #[test]
    fn a_rect_past_the_edge_is_not_contained() {
        let fb = Framebuffer::new(10, 10).unwrap();
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        assert!(fb.contains(rect(0, 0, 10, 10)));
        assert!(!fb.contains(rect(1, 0, 10, 10)));
        assert!(!fb.contains(rect(0, 65535, 1, 2)));
    }

    #[test]
    fn an_overlapping_copy_moves_the_old_pixels() {
        // Down and right by one, then back: every pixel comes from where it was.
        for (from, to) in [((0, 0), (1, 1)), ((1, 1), (0, 0)), ((0, 1), (1, 1))] {
            let before = numbered(8, 8);
            let mut fb = numbered(8, 8);
            fb.copy(
                from.0,
                from.1,
                Rect {
                    x: to.0,
                    y: to.1,
                    width: 6,
                    height: 6,
                },
            );
            for dy in 0..6 {
                for dx in 0..6 {
                    assert_eq!(
                        at(&fb, to.0 + dx, to.1 + dy),
                        at(&before, from.0 + dx, from.1 + dy)
                    );
                }
            }
        }
    }
}
