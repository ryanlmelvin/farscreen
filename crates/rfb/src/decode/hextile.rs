// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! Hextile: the rectangle in tiles of 16 by 16, each either raw or a background
//! with coloured subrectangles on it.

use std::io::{self, Read};

use crate::framebuffer::{Framebuffer, Rect};
use crate::wire::{invalid, read_u8};

const RAW: u8 = 1;
const BACKGROUND: u8 = 1 << 1;
const FOREGROUND: u8 = 1 << 2;
const SUBRECTS: u8 = 1 << 3;
const COLOURED: u8 = 1 << 4;

pub(crate) fn decode(reader: &mut impl Read, fb: &mut Framebuffer, rect: Rect) -> io::Result<()> {
    // A tile that names no background or foreground keeps the last tile's.
    let mut background = [0u8; 4];
    let mut foreground = [0u8; 4];
    for top in (0..rect.height).step_by(16) {
        for left in (0..rect.width).step_by(16) {
            let tile = Rect {
                x: rect.x + left,
                y: rect.y + top,
                width: (rect.width - left).min(16),
                height: (rect.height - top).min(16),
            };
            let flags = read_u8(reader)?;
            if flags & RAW != 0 {
                for y in tile.y..tile.y + tile.height {
                    reader.read_exact(fb.row_mut(tile.x, y, tile.width))?;
                }
                continue;
            }
            if flags & BACKGROUND != 0 {
                reader.read_exact(&mut background)?;
            }
            if flags & FOREGROUND != 0 {
                reader.read_exact(&mut foreground)?;
            }
            fb.fill(tile, background);
            if flags & SUBRECTS == 0 {
                continue;
            }
            for _ in 0..read_u8(reader)? {
                let mut colour = foreground;
                if flags & COLOURED != 0 {
                    reader.read_exact(&mut colour)?;
                }
                let (position, size) = (read_u8(reader)?, read_u8(reader)?);
                let sub = Rect {
                    x: u16::from(position >> 4),
                    y: u16::from(position & 15),
                    width: u16::from(size >> 4) + 1,
                    height: u16::from(size & 15) + 1,
                };
                if sub.x + sub.width > tile.width || sub.y + sub.height > tile.height {
                    return Err(invalid("a Hextile subrectangle outside its tile"));
                }
                fb.fill(
                    Rect {
                        x: tile.x + sub.x,
                        y: tile.y + sub.y,
                        ..sub
                    },
                    colour,
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 0];
    const BLUE: [u8; 4] = [0, 0, 255, 0];
    const GREY: [u8; 4] = [9, 9, 9, 0];

    fn pixel(fb: &Framebuffer, x: u16, y: u16) -> [u8; 4] {
        fb.row(x, y, 1).try_into().unwrap()
    }

    #[test]
    fn tiles_carry_colours_over_and_clip_at_the_edge() {
        // 20 by 18: four tiles, the right and bottom ones cut short.
        let mut fb = Framebuffer::new(20, 18).unwrap();
        let mut data = Vec::new();
        // Tile 1: red background, one blue foreground subrect at (2,3) 4 by 2.
        data.push(BACKGROUND | FOREGROUND | SUBRECTS);
        data.extend_from_slice(&RED);
        data.extend_from_slice(&BLUE);
        data.extend_from_slice(&[1, 0x23, 0x31]);
        // Tile 2 (4 wide): nothing named, so all red.
        data.push(0);
        // Tile 3 (2 tall): one coloured subrect, grey, at (0,1) 16 by 1.
        data.push(SUBRECTS | COLOURED);
        data.push(1);
        data.extend_from_slice(&GREY);
        data.extend_from_slice(&[0x01, 0xf0]);
        // Tile 4 (4 by 2): raw.
        data.push(RAW);
        data.extend((0..32).map(|i| i as u8));

        let bounds = fb.bounds();

        decode(&mut &data[..], &mut fb, bounds).unwrap();
        assert_eq!(pixel(&fb, 0, 0), RED);
        assert_eq!(pixel(&fb, 2, 3), BLUE);
        assert_eq!(pixel(&fb, 5, 4), BLUE);
        assert_eq!(pixel(&fb, 6, 4), RED);
        assert_eq!(pixel(&fb, 2, 5), RED);
        assert_eq!(pixel(&fb, 19, 15), RED);
        assert_eq!(pixel(&fb, 0, 16), RED);
        assert_eq!(pixel(&fb, 15, 17), GREY);
        assert_eq!(pixel(&fb, 16, 16), [0, 1, 2, 3]);
        assert_eq!(pixel(&fb, 19, 17), [28, 29, 30, 31]);
    }

    #[test]
    fn a_subrectangle_past_its_tile_is_an_error() {
        let mut fb = Framebuffer::new(8, 8).unwrap();
        let data = [SUBRECTS, 1, 0x70, 0x10];
        let bounds = fb.bounds();
        assert!(decode(&mut &data[..], &mut fb, bounds).is_err());
    }
}
