// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! ZRLE: the rectangle in tiles of 64 by 64, each raw, one colour, a small
//! palette or runs of colour, and all of it deflated in one zlib stream that
//! lasts the whole session.
//!
//! A pixel inside ZRLE is a "CPIXEL": for the format this client asks for, the
//! three bytes red, green, blue without the spare fourth.

use std::io::{self, Read};

use flate2::{Decompress, FlushDecompress, Status};

use crate::framebuffer::{Framebuffer, Rect};
use crate::wire::{invalid, read_u32};

pub(crate) struct Zrle {
    inflater: Decompress,
    compressed: Vec<u8>,
    plain: Vec<u8>,
    /// One tile's pixels, for the run-length types.
    tile: Vec<u8>,
}

impl Zrle {
    pub(crate) fn new() -> Self {
        Self {
            inflater: Decompress::new(true),
            compressed: Vec::new(),
            plain: Vec::new(),
            tile: Vec::new(),
        }
    }

    pub(crate) fn decode(
        &mut self,
        reader: &mut impl Read,
        fb: &mut Framebuffer,
        rect: Rect,
    ) -> io::Result<()> {
        let (width, height) = (usize::from(rect.width), usize::from(rect.height));
        let tiles = width.div_ceil(64) * height.div_ceil(64);
        // The most a rectangle can honestly inflate to: runs of one pixel cost
        // four bytes each, and a tile's header and palette stay under 512.
        let most = width * height * 4 + tiles * 512 + 1024;

        let len = read_u32(reader)? as usize;
        if len > most + 64 * 1024 {
            return Err(invalid(format!(
                "{len} bytes of ZRLE for a rectangle of {width} by {height}"
            )));
        }
        self.compressed.resize(len, 0);
        reader.read_exact(&mut self.compressed)?;
        self.inflate(most)?;

        let Self { plain, tile, .. } = self;
        let mut data = Bytes(plain);
        for top in (0..rect.height).step_by(64) {
            for left in (0..rect.width).step_by(64) {
                let area = Rect {
                    x: rect.x + left,
                    y: rect.y + top,
                    width: (rect.width - left).min(64),
                    height: (rect.height - top).min(64),
                };
                decode_tile(&mut data, fb, area, tile)?;
            }
        }
        Ok(())
    }

    /// Inflates `compressed` into `plain`. The server ends each rectangle on a
    /// flush, so everything it holds comes out.
    fn inflate(&mut self, most: usize) -> io::Result<()> {
        let Self {
            inflater,
            compressed,
            plain,
            ..
        } = self;
        plain.clear();
        let mut input = &compressed[..];
        loop {
            if plain.len() == plain.capacity() {
                if plain.len() > most {
                    return Err(invalid("ZRLE data inflates past anything its pixels need"));
                }
                plain.reserve((input.len() * 4).max(64 * 1024));
            }
            let (read, written) = (inflater.total_in(), plain.len());
            let status = inflater
                .decompress_vec(input, plain, FlushDecompress::Sync)
                .map_err(|e| invalid(format!("ZRLE data does not inflate: {e}")))?;
            let consumed = (inflater.total_in() - read) as usize;
            input = &input[consumed..];
            let full = plain.len() == plain.capacity();
            if input.is_empty() && !full {
                return Ok(());
            }
            if status == Status::StreamEnd || (!full && consumed == 0 && plain.len() == written) {
                return Err(invalid("ZRLE data ends before its rectangle does"));
            }
        }
    }
}

/// The inflated bytes not yet used.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, len: usize) -> io::Result<&'a [u8]> {
        if self.0.len() < len {
            return Err(invalid("ZRLE data ends inside a tile"));
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn colour(&mut self) -> io::Result<[u8; 4]> {
        let c = self.take(3)?;
        Ok([c[0], c[1], c[2], 0])
    }

    fn palette(&mut self, size: usize) -> io::Result<Vec<[u8; 4]>> {
        (0..size).map(|_| self.colour()).collect()
    }

    /// A run's length: one, plus every byte up to and including the first that
    /// is not 255.
    fn run(&mut self) -> io::Result<usize> {
        let mut len = 1;
        loop {
            let byte = self.byte()?;
            len += usize::from(byte);
            if byte != 255 {
                return Ok(len);
            }
        }
    }
}

fn decode_tile(
    data: &mut Bytes<'_>,
    fb: &mut Framebuffer,
    tile: Rect,
    scratch: &mut Vec<u8>,
) -> io::Result<()> {
    let width = usize::from(tile.width);
    let pixels = width * usize::from(tile.height);
    let rows = tile.y..tile.y + tile.height;
    let kind = data.byte()?;
    match kind {
        // Raw.
        0 => {
            for y in rows {
                let source = data.take(width * 3)?;
                let row = fb.row_mut(tile.x, y, tile.width);
                let (pixels, _) = row.as_chunks_mut::<4>();
                for (pixel, colour) in pixels.iter_mut().zip(source.as_chunks::<3>().0) {
                    pixel[..3].copy_from_slice(colour);
                }
            }
        }
        // One colour.
        1 => fb.fill(tile, data.colour()?),
        // A palette of 2 to 16 colours, then each pixel as an index of 1, 2 or
        // 4 bits, most significant first, each row starting on a fresh byte.
        2..=16 => {
            let palette = data.palette(usize::from(kind))?;
            let bits = match kind {
                2 => 1,
                3..=4 => 2,
                _ => 4,
            };
            for y in rows {
                let packed = data.take((width * bits).div_ceil(8))?;
                let row = fb.row_mut(tile.x, y, tile.width);
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let bit = x * bits;
                    let index = (packed[bit / 8] >> (8 - bits - bit % 8)) & ((1 << bits) - 1);
                    let colour = palette
                        .get(usize::from(index))
                        .ok_or_else(|| invalid("a ZRLE pixel outside its palette"))?;
                    *pixel = *colour;
                }
            }
        }
        // Runs: a colour and how many pixels of it, until the tile is full.
        // 128 spells each colour out; 130 and up index a palette of 2 to 127,
        // where an index without its top bit is a run of one.
        128 | 130..=255 => {
            let palette = data.palette(usize::from(kind - 128))?;
            scratch.clear();
            while scratch.len() < pixels * 4 {
                let (colour, run) = if palette.is_empty() {
                    (data.colour()?, data.run()?)
                } else {
                    let index = data.byte()?;
                    let colour = *palette
                        .get(usize::from(index & 127))
                        .ok_or_else(|| invalid("a ZRLE run outside its palette"))?;
                    (colour, if index & 128 != 0 { data.run()? } else { 1 })
                };
                if scratch.len() / 4 + run > pixels {
                    return Err(invalid("a ZRLE run past the end of its tile"));
                }
                for _ in 0..run {
                    scratch.extend_from_slice(&colour);
                }
            }
            for (y, source) in rows.zip(scratch.chunks_exact(width * 4)) {
                fb.row_mut(tile.x, y, tile.width).copy_from_slice(source);
            }
        }
        _ => return Err(invalid(format!("a ZRLE tile of type {kind}"))),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compress, Compression, FlushCompress};

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    /// A server's zlib stream: each rectangle deflated and flushed, the stream
    /// carried on to the next.
    struct Server(Compress);

    impl Server {
        fn new() -> Self {
            Self(Compress::new(Compression::default(), true))
        }

        fn rectangle(&mut self, tiles: &[u8]) -> Vec<u8> {
            let mut deflated = Vec::with_capacity(tiles.len() + 1024);
            self.0
                .compress_vec(tiles, &mut deflated, FlushCompress::Sync)
                .unwrap();
            let mut wire = (deflated.len() as u32).to_be_bytes().to_vec();
            wire.extend_from_slice(&deflated);
            wire
        }
    }

    fn decoded(width: u16, height: u16, tiles: &[u8]) -> io::Result<Framebuffer> {
        let mut fb = Framebuffer::new(width, height)?;
        let wire = Server::new().rectangle(tiles);
        let bounds = fb.bounds();
        Zrle::new().decode(&mut &wire[..], &mut fb, bounds)?;
        Ok(fb)
    }

    fn colours(fb: &Framebuffer) -> Vec<[u8; 3]> {
        let (pixels, _) = fb.pixels().as_chunks::<4>();
        pixels.iter().map(|p| [p[0], p[1], p[2]]).collect()
    }

    #[test]
    fn a_raw_tile() {
        let tiles = [&[0u8][..], &RED, &GREEN, &BLUE, &RED].concat();
        let fb = decoded(2, 2, &tiles).unwrap();
        assert_eq!(colours(&fb), [RED, GREEN, BLUE, RED]);
    }

    #[test]
    fn a_solid_tile() {
        let fb = decoded(3, 2, &[&[1u8][..], &BLUE].concat()).unwrap();
        assert_eq!(colours(&fb), [BLUE; 6]);
    }

    #[test]
    fn a_two_colour_palette_packs_a_bit_a_pixel_and_pads_each_row() {
        // 9 wide: each row is two bytes, the second with one pixel in it.
        let tiles = [
            &[2u8][..],
            &RED,
            &GREEN,
            &[0b1010_1010, 0b1000_0000],
            &[0b0000_0001, 0b0000_0000],
        ]
        .concat();
        let fb = decoded(9, 2, &tiles).unwrap();
        let got = colours(&fb);
        assert_eq!(
            got[..9],
            [GREEN, RED, GREEN, RED, GREEN, RED, GREEN, RED, GREEN]
        );
        assert_eq!(got[9..], [RED, RED, RED, RED, RED, RED, RED, GREEN, RED]);
    }

    #[test]
    fn palettes_of_three_and_five_use_two_and_four_bits() {
        let tiles = [&[3u8][..], &RED, &GREEN, &BLUE, &[0b00_01_10_00]].concat();
        assert_eq!(colours(&decoded(3, 1, &tiles).unwrap()), [RED, GREEN, BLUE]);

        let grey = [7u8, 7, 7];
        let tiles = [&[5u8][..], &RED, &GREEN, &BLUE, &grey, &grey, &[0x01, 0x23]].concat();
        assert_eq!(
            colours(&decoded(4, 1, &tiles).unwrap()),
            [RED, GREEN, BLUE, grey]
        );
    }

    #[test]
    fn plain_runs_cross_rows_and_count_past_255() {
        // 64 by 5 is 320 pixels: 300 red (255 + 44 + 1), then 20 blue.
        let tiles = [&[128u8][..], &RED, &[255, 44], &BLUE, &[19]].concat();
        let got = colours(&decoded(64, 5, &tiles).unwrap());
        assert!(got[..300].iter().all(|&c| c == RED));
        assert!(got[300..].iter().all(|&c| c == BLUE));
    }

    #[test]
    fn palette_runs_mix_single_pixels_and_runs() {
        let tiles = [&[130u8][..], &RED, &GREEN, &[0, 1, 0x80 | 1, 2, 0]].concat();
        assert_eq!(
            colours(&decoded(6, 1, &tiles).unwrap()),
            [RED, GREEN, GREEN, GREEN, GREEN, RED]
        );
    }

    #[test]
    fn a_rectangle_wider_than_a_tile_is_cut_into_tiles() {
        // 65 by 65: a full tile, a 1-wide one, a 1-tall one and a single pixel.
        let tiles = [
            &[1u8][..],
            &RED,
            &[1],
            &GREEN,
            &[1],
            &BLUE,
            &[1],
            &[7, 7, 7],
        ]
        .concat();
        let fb = decoded(65, 65, &tiles).unwrap();
        assert_eq!(fb.row(63, 63, 1)[..3], RED);
        assert_eq!(fb.row(64, 0, 1)[..3], GREEN);
        assert_eq!(fb.row(0, 64, 1)[..3], BLUE);
        assert_eq!(fb.row(64, 64, 1)[..3], [7, 7, 7]);
    }

    #[test]
    fn the_zlib_stream_carries_on_between_rectangles() {
        let mut server = Server::new();
        let first = server.rectangle(&[&[1u8][..], &RED].concat());
        let second = server.rectangle(&[&[1u8][..], &GREEN].concat());
        let mut fb = Framebuffer::new(2, 1).unwrap();
        let mut zrle = Zrle::new();
        let left = Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        zrle.decode(&mut &first[..], &mut fb, left).unwrap();
        zrle.decode(&mut &second[..], &mut fb, Rect { x: 1, ..left })
            .unwrap();
        assert_eq!(colours(&fb), [RED, GREEN]);
    }

    #[test]
    fn bad_tiles_are_errors_not_panics() {
        // A type that does not exist, a run past the tile, an index past the
        // palette, and data that stops short.
        assert!(decoded(2, 2, &[17]).is_err());
        assert!(decoded(2, 2, &[&[128u8][..], &RED, &[4]].concat()).is_err());
        assert!(
            decoded(
                2,
                1,
                &[&[3u8][..], &RED, &GREEN, &BLUE, &[0b1100_0000]].concat()
            )
            .is_err()
        );
        assert!(decoded(2, 2, &[&[0u8][..], &RED].concat()).is_err());
        assert!(decoded(2, 2, &[&[130u8][..], &RED, &GREEN, &[5]].concat()).is_err());
    }

    #[test]
    fn a_length_no_rectangle_could_need_is_refused_before_reading_it() {
        let mut fb = Framebuffer::new(2, 2).unwrap();
        let wire = 0x4000_0000u32.to_be_bytes();
        let bounds = fb.bounds();
        assert!(Zrle::new().decode(&mut &wire[..], &mut fb, bounds).is_err());
    }
}
